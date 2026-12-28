import SwiftUI
#if os(iOS)
import UIKit
#endif

extension SignInAction {
    static func request(_ operation: String, name: String = "", code: String = "", transaction: String = "") -> Self {
        Self(operation: operation, name: name, code: code, transaction: transaction, credential: "")
    }
}

extension AccountAction {
    static func request(_ operation: String, target: String = "", value: String = "", enabled: Bool = false,
                        settings: PlaybackDefaults? = nil, profileID: String = "") -> Self {
        Self(operation: operation, target: target, value: value, enabled: enabled, settings: settings, profileId: profileID)
    }
}

extension DeviceAction {
    static func request(_ operation: String, target: String = "", item: String = "", state: String = "",
                        position: UInt32 = 0, message: String = "", session: String = "") -> Self {
        Self(operation: operation, target: target, name: "", itemId: item, title: "", state: state,
             positionMs: position, durationMs: 0, message: message, sessionId: session)
    }
}

@MainActor @Observable
final class AppleSession {
    #if os(tvOS)
    static let platform = "Apple TV"
    #elseif os(macOS)
    static let platform = "Mac"
    #else
    static let platform = UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
    #endif

    private(set) var catalog: CatalogStore?
    private(set) var status: SignInResult?
    private(set) var pairing: SignInResult?
    private(set) var account: AccountView?
    private(set) var devices: DeviceView?
    private(set) var busy = false
    private(set) var message = ""
    private(set) var notice = ""
    private(set) var deviceError = ""
    private var noticeTask: Task<Void, Never>?
    private var pairDeadline = ContinuousClock.now
    private(set) var invitation = ""
    private var service: Client?
    private var token = ""
    private var generation = 0
    private var deviceRevision = 0
    private var accountRevision = 0
    private var bootstrap: CatalogStore?
    private(set) var servers = Servers()
    private(set) var managingServers = false
    var endpoint: String? { Servers.overrideAddress ?? servers.selected }
    var canChooseServer: Bool { Servers.overrideAddress == nil }

    init() {
        if canChooseServer {
            do { servers = try Servers.read() }
            catch { message = "Couldn’t restore your server list. Check the app’s saved settings." }
        }
        if let endpoint { bootstrap = CatalogStore(signInOnly: true, server: endpoint) }
        else { managingServers = true }
    }

    func showServers() {
        guard canChooseServer, catalog == nil, !busy else { return }
        cancelPair()
        message = ""
        managingServers = true
    }

    func updateServer(_ address: String, remove: Bool = false) {
        guard canChooseServer, catalog == nil, !busy, managingServers else { return }
        do {
            let previous = endpoint
            servers = try servers.updating(address, remove: remove)
            message = ""
            if previous != endpoint {
                generation += 1
                status = nil
                pairing = nil
                bootstrap = endpoint.map { CatalogStore(signInOnly: true, server: $0) }
            }
            if !remove { managingServers = false }
        } catch let error as URLError where error.code == .badURL {
            message = "Enter an HTTPS server address without a path or credentials."
        } catch {
            message = "Couldn’t save the server list. Check storage or remove an unused server."
        }
    }
    var canLink: Bool { account?.me?.admin == true }

    func authenticate(_ action: SignInAction) async {
        guard !busy, catalog == nil, !managingServers, let bootstrap else { return }
        guard let client = bootstrap.client else { message = bootstrap.error; return }
        let current = generation
        busy = true
        message = ""
        defer { if current == generation { busy = false } }
        do {
            let result = try await client.signIn(action: action)
            guard current == generation, !Task.isCancelled else { return }
            switch action.operation {
            case "status":
                guard ["local", "passkey", "oidc"].contains(result.mode) else { throw SessionError.invalid }
                status = result
            case "pair":
                guard !result.transaction.isEmpty, !result.code.isEmpty, result.expiresIn > 0,
                      PairingLink.payload(address: result.url, code: result.code) != nil
                else { throw SessionError.invalid }
                pairDeadline = ContinuousClock.now.advanced(by: .seconds(min(300, Int(result.expiresIn))))
                pairing = result
            default: try await start(result, client: client, current: current)
            }
        } catch {
            guard current == generation, !Task.isCancelled else { return }
            message = "Couldn’t sign in. Check your connection and sign-in details."
        }
    }

    private enum SessionError: Error { case invalid }

    func poll(_ pair: SignInResult) async {
        guard let client = bootstrap?.client else { return }
        let current = generation
        let deadline = pairDeadline
        do {
            while ContinuousClock.now < deadline {
                try await Task.sleep(for: .seconds(3))
                guard generation == current, pairing?.transaction == pair.transaction else { return }
                guard ContinuousClock.now < deadline else { throw SessionError.invalid }
                let result = try await client.signIn(action: .request("poll", transaction: pair.transaction))
                guard generation == current, !Task.isCancelled, pairing?.transaction == pair.transaction else { return }
                guard ContinuousClock.now < deadline else { throw SessionError.invalid }
                if !result.token.isEmpty {
                    try await start(result, client: client, current: current)
                    return
                }
            }
            throw SessionError.invalid
        } catch {
            guard generation == current, !Task.isCancelled else { return }
            pairing = nil
            message = "Pairing did not complete. Request a new code."
        }
    }

    func cancelPair() {
        generation += 1
        busy = false
        pairing = nil
    }

    func expirePair(_ pair: SignInResult) async {
        do { try await Task.sleep(until: pairDeadline, clock: .continuous) } catch { return }
        guard !Task.isCancelled, pairing?.transaction == pair.transaction else { return }
        cancelPair()
        message = "This code expired. Request a new code."
    }

    private func start(_ result: SignInResult, client: Client, current: Int) async throws {
        let signed = try client.withSession(userId: result.userId, token: result.token)
        let view = try await signed.manage(action: .request("view"))
        guard current == generation, !Task.isCancelled, view.me?.id == result.userId else { throw SessionError.invalid }
        try install(view, token: result.token)
        service = signed
        token = result.token
        pairing = nil
        status = nil
    }

    private func install(_ view: AccountView, token: String, reset: Bool = false) throws {
        guard let me = view.me, me.enabled, !view.deviceId.isEmpty else { throw SessionError.invalid }
        if let prior = account {
            guard prior.me?.id == me.id, prior.deviceId == view.deviceId else { throw SessionError.invalid }
        }
        if reset || account?.profileRevision != view.profileRevision ||
            account?.sharedHistory != view.sharedHistory || account?.sharedUserId != view.sharedUserId ||
            account?.me?.id != me.id || account?.me?.admin != me.admin || account?.me?.manager != me.manager ||
            account?.me?.householdId != me.householdId {
            let effective = view.sharedHistory ? view.sharedUserId : me.id
            guard !effective.isEmpty else { throw SessionError.invalid }
            let next = CatalogStore(account: (me.id, token, effective), server: endpoint)
            guard next.client != nil, next.profileClient != nil else { throw SessionError.invalid }
            catalog?.invalidate()
            catalog = next
            deviceRevision += 1
            devices = nil
            deviceError = ""
            invitation = ""
        }
        account = view
        if !view.invitation.isEmpty { invitation = view.invitation }
    }

    func signOut(expired: Bool = false, chooseServer: Bool = false) async {
        let previous = service
        generation += 1
        let current = generation
        deviceRevision += 1
        catalog?.invalidate()
        catalog = nil
        account = nil
        service = nil
        devices = nil
        deviceError = ""
        noticeTask?.cancel()
        notice = ""
        status = nil
        pairing = nil
        invitation = ""
        token = ""
        message = ""
        busy = true
        bootstrap = CatalogStore(signInOnly: true, server: endpoint)
        var uncertain = false
        if !expired, let previous {
            do { _ = try await previous.signIn(action: .request("logout")) }
            catch { uncertain = true }
        }
        guard current == generation else { return }
        busy = false
        if chooseServer && canChooseServer { managingServers = true }
        else { await authenticate(.request("status")) }
        guard current == generation else { return }
        if expired { message = "Session expired. Sign in again." }
        if uncertain { message = "Signed out here. The server did not confirm device revocation." }
    }

    private func failure(_ error: Error, message: String) async {
        if let error = error as? ClientError, case .Rpc(let code, _) = error, code == 16 {
            await signOut(expired: true)
        } else { self.message = message }
    }

    private func notify(_ text: String) {
        noticeTask?.cancel()
        notice = text
        noticeTask = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(3)) } catch { return }
            self?.notice = ""
        }
    }

    @discardableResult
    func change(_ action: AccountAction) async -> Bool {
        guard !busy, let service else { return false }
        accountRevision += 1
        let current = generation
        busy = true
        message = ""
        defer { if generation == current { busy = false } }
        do {
            let result = try await service.manage(action: action)
            guard generation == current else { return false }
            try install(result, token: token, reset: action.operation == "profile" && action.target == account?.me?.id)
            notify(action.operation == "view" ? "Account refreshed." : "Saved.")
            return true
        } catch {
            guard generation == current else { return false }
            if action.operation == "history" || action.operation == "move" && action.target == account?.me?.id {
                await signOut()
            } else {
                await failure(error, message: "Couldn’t confirm this change. Refresh the account before another attempt.")
            }
            return false
        }
    }

    func approve(_ code: String) async -> Bool {
        guard !busy, let service else { return false }
        let current = generation
        busy = true
        message = ""
        defer { if current == generation { busy = false } }
        do {
            _ = try await service.signIn(action: .request("approve", code: code))
            guard current == generation else { return false }
            notify("Device approved.")
            return true
        } catch {
            if current == generation { await failure(error, message: "Couldn’t confirm device approval. Check the other device.") }
            return false
        }
    }

    func refreshDevices() async {
        guard let service else { return }
        deviceRevision += 1
        let current = deviceRevision
        do {
            let result = try await service.connect(action: .request("list"))
            guard current == deviceRevision, !Task.isCancelled else { return }
            devices = result
            deviceError = ""
        } catch {
            guard current == deviceRevision, !Task.isCancelled else { return }
            devices = nil
            deviceError = "Couldn’t load devices and history. Check your connection and retry."
            if let error = error as? ClientError, case .Rpc(let code, _) = error, code == 16 {
                await signOut(expired: true)
            }
        }
    }

    @discardableResult
    func send(_ action: DeviceAction) async -> Bool {
        guard !busy, let service else { return false }
        let current = generation
        busy = true
        message = ""
        defer { if current == generation { busy = false } }
        do {
            _ = try await service.connect(action: action)
            guard generation == current else { return false }
            notify(["revoke", "allow", "share"].contains(action.operation) ? "Saved." : "Command sent.")
            await refreshDevices()
            return generation == current
        } catch {
            guard generation == current else { return false }
            await failure(error, message: "Couldn’t confirm the request. Check the device before another attempt.")
            return false
        }
    }

    func pulse(_ action: DeviceAction, from store: CatalogStore) async -> DeviceAction? {
        guard let service, catalog === store, !busy else { return nil }
        let revision = accountRevision
        do {
            let refreshed = try await service.manage(action: .request("view"))
            guard !Task.isCancelled, !busy, catalog === store, revision == accountRevision else { return nil }
            try install(refreshed, token: token)
            guard catalog === store else { return nil }
            let result = try await service.connect(action: action)
            if catalog === store && message == "Device connection interrupted." { message = "" }
            guard !Task.isCancelled, catalog === store, revision == accountRevision, let command = result.command,
                  AccountPolicy.accepts(command, device: refreshed.deviceId, session: action.sessionId) else { return nil }
            return command
        } catch {
            guard !Task.isCancelled, catalog === store else { return nil }
            await failure(error, message: "Device connection interrupted.")
            return nil
        }
    }
}

struct AccountRoot: View {
    @State private var session = AppleSession()

    var body: some View {
        Group {
            if let store = session.catalog {
                HomeView(store: store).id(ObjectIdentifier(store))
                    .overlay(alignment: .bottom) { AccountNotice() }
            } else if session.managingServers {
                ServerPicker(session: session)
            } else {
                SignInScreen(session: session)
            }
        }
        .environment(session)
        .task(id: session.managingServers) {
            if !session.managingServers && session.status == nil {
                await session.authenticate(.request("status"))
            }
        }
    }
}

private struct SignInScreen: View {
    let session: AppleSession
    @State private var registering = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
                DotGlyph(symbol: "play.fill", size: 66)
                Text("Sign in to Screenroom").font(ScreenroomTheme.heading)
                if let address = session.endpoint, !address.isEmpty, !session.canChooseServer {
                    Text(address).font(ScreenroomTheme.caption)
                }
                if let address = session.endpoint, session.canChooseServer, session.pairing == nil {
                    Button { session.showServers() } label: {
                        HStack {
                            Label(address, systemImage: "server.rack").lineLimit(2)
                            Image(systemName: "chevron.down")
                        }
                        .font(ScreenroomTheme.caption)
                    }
                    .buttonStyle(DotButtonStyle(kind: .link))
                    .accessibilityIdentifier("server.manage")
                    .accessibilityHint("Switch or manage servers")
                }
                if let pair = session.pairing {
                    PairingCode(address: pair.url, code: pair.code)
                    Button("Cancel") { session.cancelPair() }
                        .task(id: pair.transaction) { await session.poll(pair) }
                        .task(id: pair.transaction) { await session.expirePair(pair) }
                } else if let status = session.status {
                    if status.mode == "local" {
                        ForEach(status.users, id: \.id) { user in
                            Button(user.displayName) { Task { await session.authenticate(.request("select", code: user.id)) } }
                                .accessibilityIdentifier("signin.user.\(user.id)")
                        }
                        let title = status.needsAdmin ? "Create the first administrator" : "Join with an invitation"
                        Button(title) { registering = true }
                            .sheet(isPresented: $registering) {
                                RegistrationSheet(title: title, needsAdmin: status.needsAdmin)
                            }
                    } else {
                        Text(status.mode == "oidc" ? "Use your organization’s sign-in page." : "Use your passkey in a browser.")
                    }
                    Button {
                        Task { await session.authenticate(.request("pair", name: AppleSession.platform)) }
                    } label: { Label("Get a device code", systemImage: "qrcode") }
                } else if !session.busy {
                    Button("Retry") { Task { await session.authenticate(.request("status")) } }
                        .accessibilityIdentifier("core.retry")
                }
                if session.busy { CatalogSkeleton(shape: .settings, rows: 2) }
                if !session.message.isEmpty {
                    Text(session.message).foregroundStyle(ScreenroomTheme.error).accessibilityIdentifier("core.error")
                }
            }
            .disabled(session.busy)
            .frame(maxWidth: 560 * ScreenroomTheme.scale, alignment: .leading)
            .padding(ScreenroomTheme.inset)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ScreenroomTheme.content.ignoresSafeArea())
        .preferredColorScheme(.dark)
        .buttonStyle(DotButtonStyle())
        .font(ScreenroomTheme.body)
        .foregroundStyle(ScreenroomTheme.text)
    }
}

private struct RegistrationSheet: View {
    @Environment(AppleSession.self) private var session
    let title: String
    let needsAdmin: Bool
    @State private var name = ""
    @State private var code = ""

    var body: some View {
        AccountSheet(title: title) {
            AccountField(label: "Your name", text: $name)
            SecureField(needsAdmin ? "Administrator claim code" : "Invitation code", text: $code)
            Button("Create account") {
                let request = SignInAction.request("register", name: name, code: code)
                code = ""
                Task { await session.authenticate(request) }
            }.disabled(name.isEmpty || code.isEmpty)
        }
    }
}

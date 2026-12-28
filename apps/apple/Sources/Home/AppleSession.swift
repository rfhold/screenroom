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
    private(set) var invitation = ""
    private var service: Client?
    private var token = ""
    private var generation = 0
    private var deviceRevision = 0
    private var accountRevision = 0
    private var bootstrap = CatalogStore(signInOnly: true)
    var canLink: Bool { account?.me?.admin == true }

    func authenticate(_ action: SignInAction) async {
        guard !busy, catalog == nil else { return }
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
                      let url = URLComponents(string: result.url), url.host != nil, url.user == nil, url.query == nil, url.fragment == nil,
                      url.password == nil, url.scheme == "https" || (url.scheme == "http" && ["localhost", "127.0.0.1", "::1", "[::1]"].contains(url.host ?? ""))
                else { throw SessionError.invalid }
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
        guard let client = bootstrap.client else { return }
        let current = generation
        let deadline = ContinuousClock.now.advanced(by: .seconds(Int(pair.expiresIn)))
        do {
            while ContinuousClock.now < deadline {
                try await Task.sleep(for: .seconds(3))
                guard generation == current, pairing?.transaction == pair.transaction else { return }
                let result = try await client.signIn(action: .request("poll", transaction: pair.transaction))
                guard generation == current, !Task.isCancelled, pairing?.transaction == pair.transaction else { return }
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
            let next = CatalogStore(account: (me.id, token, effective))
            guard next.client != nil, next.profileClient != nil else { throw SessionError.invalid }
            catalog?.invalidate()
            catalog = next
            deviceRevision += 1
            devices = nil
            invitation = ""
        }
        account = view
        if !view.invitation.isEmpty { invitation = view.invitation }
    }

    func signOut(expired: Bool = false) async {
        let previous = service
        generation += 1
        let current = generation
        deviceRevision += 1
        catalog?.invalidate()
        catalog = nil
        account = nil
        service = nil
        devices = nil
        status = nil
        pairing = nil
        invitation = ""
        token = ""
        message = ""
        busy = true
        bootstrap = CatalogStore(signInOnly: true)
        var uncertain = false
        if !expired, let previous {
            do { _ = try await previous.signIn(action: .request("logout")) }
            catch { uncertain = true }
        }
        guard current == generation else { return }
        busy = false
        await authenticate(.request("status"))
        if expired { message = "Session expired. Sign in again." }
        if uncertain { message = "Signed out here. The server did not confirm device revocation." }
    }

    private func failure(_ error: Error, message: String) async {
        if let error = error as? ClientError, case .Rpc(let code, _) = error, code == 16 {
            await signOut(expired: true)
        } else { self.message = message }
    }

    func change(_ action: AccountAction) async {
        guard !busy, let service else { return }
        accountRevision += 1
        let current = generation
        busy = true
        message = ""
        defer { if generation == current { busy = false } }
        do {
            let result = try await service.manage(action: action)
            guard generation == current else { return }
            try install(result, token: token, reset: action.operation == "profile" && action.target == account?.me?.id)
            if action.operation != "view" { message = "Saved." }
        } catch {
            guard generation == current else { return }
            if action.operation == "history" || action.operation == "move" && action.target == account?.me?.id {
                await signOut()
            } else {
                await failure(error, message: "Couldn’t confirm this change. Refresh the account before another attempt.")
            }
        }
    }

    func approve(_ code: String) async {
        guard !busy, let service else { return }
        let current = generation
        busy = true
        message = ""
        defer { if current == generation { busy = false } }
        do {
            _ = try await service.signIn(action: .request("approve", code: code))
            if current == generation { message = "Device approved." }
        } catch {
            if current == generation { await failure(error, message: "Couldn’t confirm device approval. Check the other device.") }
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
        } catch {
            guard current == deviceRevision, !Task.isCancelled else { return }
            devices = nil
            await failure(error, message: "Couldn’t load devices and history.")
        }
    }

    func send(_ action: DeviceAction) async {
        guard !busy, let service else { return }
        let current = generation
        busy = true
        message = ""
        defer { if current == generation { busy = false } }
        do {
            _ = try await service.connect(action: action)
            guard generation == current else { return }
            message = ["revoke", "allow", "share"].contains(action.operation) ? "Saved." : "Command sent."
            await refreshDevices()
        } catch {
            guard generation == current else { return }
            await failure(error, message: "Couldn’t confirm the request. Check the device before another attempt.")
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
            } else {
                SignInScreen(session: session)
            }
        }
        .environment(session)
        .task { await session.authenticate(.request("status")) }
    }
}

private struct SignInScreen: View {
    let session: AppleSession
    @State private var name = ""
    @State private var code = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
                DotGlyph(symbol: "play.fill", size: 66)
                Text("Sign in to Screenroom").font(ScreenroomTheme.heading)
                if let pair = session.pairing {
                    Text("Open this address in a browser and approve this device.")
                    Text(pair.url).font(ScreenroomTheme.body).privacySensitive()
                    Text(pair.code).font(ScreenroomTheme.heading.monospaced()).privacySensitive()
                    Button("Cancel") { session.cancelPair() }
                        .task(id: pair.transaction) { await session.poll(pair) }
                } else if let status = session.status {
                    if status.mode == "local" {
                        ForEach(status.users, id: \.id) { user in
                            Button(user.displayName) { Task { await session.authenticate(.request("select", code: user.id)) } }
                                .accessibilityIdentifier("signin.user.\(user.id)")
                        }
                        Text(status.needsAdmin ? "Create the first administrator" : "Join with an invitation")
                        TextField("Your name", text: $name)
                        SecureField(status.needsAdmin ? "Administrator claim code" : "Invitation code", text: $code)
                        Button("Create account") {
                            let request = SignInAction.request("register", name: name, code: code)
                            code = ""
                            Task { await session.authenticate(request) }
                        }.disabled(name.isEmpty || code.isEmpty)
                    } else {
                        Text(status.mode == "oidc" ? "Use your organization’s sign-in page." : "Use your passkey in a browser.")
                    }
                    Button("Get a device code") {
                        Task { await session.authenticate(.request("pair", name: AppleSession.platform)) }
                    }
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

import SwiftUI

struct PlayOnDeviceMenu: View {
    let item: CatalogItem

    var body: some View {
        DeviceChooser(item: item).id(item.id)
    }
}

private struct DeviceChooser: View {
    @Environment(AppleSession.self) private var session
    @Environment(CatalogStore.self) private var catalog
    @State private var loading = false
    @State private var choosing = false
    @State private var error = ""
    let item: CatalogItem

    private var targets: [DeviceInfo] {
        session.devices?.devices.filter { $0.canControl && $0.id != session.account?.deviceId } ?? []
    }

    var body: some View {
        Button { loading = true } label: {
            if loading { ProgressView() }
            else { Image(systemName: "tv").frame(minWidth: 24) }
        }
        .buttonStyle(DotButtonStyle(kind: .tab))
        .disabled(session.busy || loading)
        .accessibilityLabel("Play on another device")
        .accessibilityIdentifier("detail.remote")
        .task(id: loading) {
            guard loading else { return }
            await session.refreshDevices()
            guard !Task.isCancelled, session.catalog === catalog else { return }
            loading = false
            choosing = true
        }
        .confirmationDialog("Play \(item.title) on…", isPresented: $choosing, titleVisibility: .visible) {
            ForEach(targets, id: \.id) { device in
                Button("\(device.name) · \(device.userName) · \(device.id.prefix(6))") {
                    Task {
                        guard session.catalog === catalog, targets.contains(where: { $0.id == device.id }) else { return }
                        let sent = await session.send(.request("play", target: device.id, item: item.id))
                        if !sent, session.catalog === catalog { error = session.message }
                    }
                }
            }
            Button("Refresh devices") { loading = true }
            Button("Cancel", role: .cancel) {}
        } message: {
            if !session.deviceError.isEmpty { Text(session.deviceError) }
            else if targets.isEmpty { Text("Open Screenroom on another device, then refresh.") }
        }
        .alert("Playback request failed", isPresented: Binding(get: { !error.isEmpty }, set: {
            if !$0 { error = "" }
        })) {
            Button("OK", role: .cancel) {}
        } message: { Text(error) }
    }
}

struct DevicePane: View {
    @Environment(AppleSession.self) private var session
    @Environment(\.scenePhase) private var phase
    let history: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let list = session.devices {
                if history {
                    if list.history.isEmpty { Text("No recent playback.") }
                    ForEach(list.history.indices, id: \.self) { index in
                        let entry = list.history[index]
                        VStack(alignment: .leading, spacing: 4) {
                            Text(entry.title).font(ScreenroomTheme.body.weight(.medium))
                            Text("\(entry.userName) · \(entry.name) · \(entry.positionMs / 1000)s · \(entry.updated)")
                                .font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                        }
                        .accessibilityElement(children: .combine)
                        #if os(tvOS)
                        .focusable()
                        #endif
                        Divider()
                    }
                } else {
                    if list.devices.isEmpty { Text("No devices. Open Screenroom on another device.") }
                    ForEach(list.devices, id: \.id) { device in
                        DeviceRow(device: device)
                    }
                }
            } else if !session.deviceError.isEmpty {
                Text(session.deviceError).foregroundStyle(ScreenroomTheme.error)
            } else {
                CatalogSkeleton(shape: .settings, rows: 3)
            }
            AccountRow(history ? "Refresh history" : "Refresh devices", "arrow.clockwise") {
                Task { await session.refreshDevices() }
            }
        }
        .task(id: phase) {
            guard phase == .active else { return }
            while !Task.isCancelled {
                await session.refreshDevices()
                do { try await Task.sleep(for: .seconds(5)) } catch { return }
            }
        }
    }
}

private struct DeviceRow: View {
    @Environment(AppleSession.self) private var session
    let device: DeviceInfo
    @State private var details = false
    @State private var revoke = false

    private var here: Bool { device.id == session.account?.deviceId }
    private var owner: Bool { device.userId == session.account?.me?.id }
    private var detail: String {
        [device.userName, here ? "This device" : String(device.id.prefix(6)), device.state, device.title, device.shared ? "Shared" : ""]
            .filter { !$0.isEmpty }.joined(separator: " · ")
    }

    var body: some View {
        AccountRow(device.name, here ? "checkmark.circle" : "tv", detail: detail) { details = true }
            .sheet(isPresented: $details) {
                AccountSheet(title: device.name, close: "Done") {
                    Text(detail).font(ScreenroomTheme.caption)
                    if !device.sessionId.isEmpty {
                        DevicePlayback(device: device).id(device.sessionId)
                    }
                    if owner { permissions }
                }
            }
    }

    @ViewBuilder private var permissions: some View {
        if session.account?.me?.householdId.isEmpty == false {
            Divider()
            Text("Household access").accessibilityAddTraits(.isHeader)
            AccountRow(device.shared ? "Make personal" : "Share with household", "person.2") {
                send("share", state: device.shared ? "off" : "on")
            }
            if device.shared {
                Text(device.allowControl
                     ? "Household members can control this device. After making it personal, turn off household control to withdraw access."
                     : "Sharing lets household members control this device. Make it personal to stop sharing control.")
                    .font(ScreenroomTheme.caption)
            } else {
                AccountRow(device.allowControl ? "Turn off household control" : "Allow household control", "appletvremote.gen1") {
                    send("allow", state: device.allowControl ? "off" : "on")
                }
            }
        }
        if !here {
            Divider()
            AccountRow("Revoke device", "rectangle.portrait.and.arrow.right") { revoke = true }
                .alert("Sign out \(device.name)?", isPresented: $revoke) {
                    Button("Revoke", role: .destructive) { send("revoke") }
                    Button("Cancel", role: .cancel) {}
                }
        }
    }

    private func send(_ operation: String, state: String = "") {
        let action = DeviceAction.request(operation, target: device.id, state: state, session: device.sessionId)
        Task {
            if await session.send(action), operation == "revoke" { details = false }
        }
    }
}

private struct DevicePlayback: View {
    @Environment(AppleSession.self) private var session
    let device: DeviceInfo
    @State private var stopping = false

    private func send(_ operation: String, position: UInt32 = 0) {
        let action = DeviceAction.request(operation, target: device.id, position: position, session: device.sessionId)
        Task { await session.send(action) }
    }

    var body: some View {
        Text("\(device.positionMs / 1000)s / \(device.durationMs / 1000)s")
        if device.canControl {
            HStack {
                Button {
                    send("seek", position: UInt32(clamping: Int64(device.positionMs) - 10000))
                } label: { Label("Back 10 seconds", systemImage: "gobackward.10") }
                let paused = device.state == "paused"
                Button { send(paused ? "resume" : "pause") } label: {
                    Label(paused ? "Resume" : "Pause", systemImage: paused ? "play.fill" : "pause.fill")
                }
                Button {
                    let target = UInt32(clamping: Int64(device.positionMs) + 10000)
                    send("seek", position: device.durationMs == 0 ? target : min(device.durationMs, target))
                } label: { Label("Forward 10 seconds", systemImage: "goforward.10") }
            }
            .labelStyle(.iconOnly)
        }
        if device.canStop {
            AccountRow("Stop playback", "stop.fill") { stopping = true }
                .sheet(isPresented: $stopping) {
                    AccountEdit(title: "Stop on \(device.name)?", label: "Optional message", submit: "Stop playback",
                                hint: device.title, optional: true) { message in
                        await session.send(.request("stop", target: device.id, message: message, session: device.sessionId))
                    }
                }
        }
    }
}

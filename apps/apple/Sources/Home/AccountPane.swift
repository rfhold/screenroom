import SwiftUI

struct AccountPane: View {
    @Environment(AppleSession.self) private var session
    @Environment(CatalogStore.self) private var catalog
    let section: String
    let account: AccountView
    let me: AccountMember
    @State private var code = ""
    @State private var name = ""
    @State private var household = ""
    @State private var memberID = ""
    @State private var pending: AccountAction?
    @State private var explanation = ""

    private func change(_ action: AccountAction) {
        Task { await session.change(action) }
    }

    private func confirm(_ label: String, _ action: AccountAction) -> some View {
        Button(label) {
            explanation = label
            pending = action
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            Text(section).font(ScreenroomTheme.section).accessibilityAddTraits(.isHeader)
            if session.busy { LoadingLabel("Updating…") }
            if !session.message.isEmpty { Text(session.message).foregroundStyle(ScreenroomTheme.status) }
            switch section {
            case "Profile": profile
            case "Household": householdPane
            case "Administration":
                if me.admin { members(account.users, administrative: true) }
            case "Playback": defaults
            case "Devices", "History": DevicePane(history: section == "History")
            default: EmptyView()
            }
            Button("Refresh account") { change(.request("view")) }
        }
        .disabled(session.busy)
        .onChange(of: section) { _, _ in
            memberID = ""
            name = ""
            code = ""
            pending = nil
        }
        .alert(explanation + "?", isPresented: Binding(get: { pending != nil }, set: { if !$0 { pending = nil } }),
               presenting: pending) { action in
            Button("Confirm") { change(action) }
            Button("Cancel", role: .cancel) {}
        }
    }

    @ViewBuilder private var profile: some View {
        Text(me.name).font(ScreenroomTheme.section)
        if me.admin { Text("Server administrator") }
        if me.manager { Text("Household administrator") }
        TextField("New display name", text: $name)
        Button("Save name") { change(.request("name", target: me.id, value: name)) }.disabled(name.isEmpty)
        if !account.household.isEmpty {
            Text(account.sharedHistory ? "History: \(account.household)" : "History: personal")
            confirm(account.sharedHistory ? "Use personal history" : "Use household history",
                    .request("history", enabled: !account.sharedHistory))
        }
        Text("Approve only a code from a device you trust.")
        TextField("Device code", text: $code).privacySensitive()
        Button("Approve device") {
            let value = code.trimmingCharacters(in: .whitespacesAndNewlines)
            code = ""
            Task { await session.approve(value) }
        }.disabled(code.isEmpty)
        Button("Sign out or switch accounts") { Task { await session.signOut() } }
            .accessibilityIdentifier("account.logout")
    }

    @ViewBuilder private var householdPane: some View {
        if me.householdId.isEmpty || me.admin || me.manager {
            TextField("Household name", text: $household)
            Button(me.householdId.isEmpty ? "Create household" : "Rename household") {
                change(.request(me.householdId.isEmpty ? "create" : "rename", value: household))
            }.disabled(household.isEmpty)
        }
        if me.admin || me.manager {
            Button("Create invitation") { change(.request("invite")) }
            if !session.invitation.isEmpty {
                Text("Single-use invitation")
                Text(session.invitation).font(ScreenroomTheme.body.monospaced()).privacySensitive()
                    #if !os(tvOS)
                    .textSelection(.enabled)
                    #endif
            }
        }
        if !me.householdId.isEmpty {
            Text(account.household).font(ScreenroomTheme.section)
            members(account.members, administrative: false)
            confirm("Leave \(account.household)", .request("move", target: me.id))
        }
    }

    private func members(_ values: [AccountMember], administrative: Bool) -> some View {
        ForEach(values, id: \.id) { member in
            let role = member.manager ? "Household administrator" : "Member"
            let label = [member.name, member.admin ? "Server administrator" : "", member.householdId.isEmpty ? "" : role,
                         member.enabled ? "" : "Disabled"].filter { !$0.isEmpty }.joined(separator: " · ")
            if administrative || me.manager && !member.admin {
                Button(label) { memberID = memberID == member.id ? "" : member.id; name = "" }
                    .buttonStyle(DotButtonStyle(kind: .row, selected: memberID == member.id))
                if member.id == memberID { memberActions(member, administrative: administrative) }
            } else { Text(label) }
        }
    }

    @ViewBuilder private func memberActions(_ member: AccountMember, administrative: Bool) -> some View {
        if !member.householdId.isEmpty {
            confirm(member.manager ? "Remove household administrator role from \(member.name)" : "Make \(member.name) a household administrator",
                    .request("manager", target: member.id, enabled: !member.manager))
            if member.id != me.id && (administrative || !member.manager) {
                confirm("Remove \(member.name) from household", .request("move", target: member.id))
            }
        }
        if administrative {
            TextField("New name for \(member.name)", text: $name)
            Button("Save name") { change(.request("name", target: member.id, value: name)) }.disabled(name.isEmpty)
            confirm(member.admin ? "Remove server administrator role from \(member.name)" : "Make \(member.name) a server administrator",
                    .request("admin", target: member.id, enabled: !member.admin))
            if member.id != me.id {
                confirm(member.enabled ? "Disable \(member.name)" : "Enable \(member.name)",
                        .request("enabled", target: member.id, enabled: !member.enabled))
            }
            ForEach(account.households, id: \.id) { home in
                if member.householdId == home.id { Text("Household: \(home.displayName)") }
                else {
                    confirm("Move \(member.name) to \(home.displayName)", .request("move", target: member.id, value: home.id))
                }
            }
            let profile = catalog.jellyfinProfile
            if profile.known, !profile.source.isEmpty {
                Text("Jellyfin · \(profile.sources.first { $0.id == profile.source }?.displayName ?? "Selected server")")
                ForEach(profile.profiles, id: \.id) { choice in
                    confirm("Link \(choice.displayName) to \(member.name)",
                            .request("profile", target: member.id, value: profile.source, profileID: choice.id))
                }
                confirm("Unlink \(member.name)’s Jellyfin profile", .request("profile", target: member.id, value: profile.source))
            } else { Text("Select a Jellyfin server in Profile to assign a profile.") }
        }
    }

    @ViewBuilder private var defaults: some View {
        Text("Device choices override personal choices. Personal choices override household defaults.")
        if let value = account.effective {
            Text("Audio: \(value.audio.isEmpty ? "auto" : value.audio) · Subtitles: \(value.subtitles.isEmpty ? "auto" : value.subtitles) · Autoplay: \(value.autoplay == "off" ? "off" : "on") · \(value.bitrateKbps == 0 ? "Automatic bitrate" : "\(value.bitrateKbps) kbps")")
        }
        if let value = account.deviceDefaults { DefaultsEditor(title: "This device", scope: "device", value: value) }
        if let value = account.userDefaults { DefaultsEditor(title: "Personal", scope: "user", value: value) }
        if !me.householdId.isEmpty, me.admin || me.manager, let value = account.householdDefaults {
            DefaultsEditor(title: "Household", scope: "household", value: value)
        }
    }
}

private struct DefaultsEditor: View {
    @Environment(AppleSession.self) private var session
    let title: String
    let scope: String
    let value: PlaybackDefaults
    @State private var audio = ""
    @State private var subtitles = ""
    @State private var autoplay = ""
    @State private var bitrate = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(ScreenroomTheme.section)
            Text("Leave a field blank to inherit its value. Use language tags or auto. Subtitles also accept off.")
                .font(ScreenroomTheme.caption)
            TextField("Audio language", text: $audio)
            TextField("Subtitle language", text: $subtitles)
            TextField("Bitrate in kbps", text: $bitrate)
            Text("Autoplay next episode")
            HStack {
                ForEach(["", "on", "off"], id: \.self) { option in
                    Button(option.isEmpty ? "Inherit" : option.capitalized) { autoplay = option }
                        .buttonStyle(DotButtonStyle(kind: .tab, selected: autoplay == option))
                        .accessibilityAddTraits(autoplay == option ? .isSelected : [])
                }
            }
            Button("Save \(title.lowercased()) defaults") {
                let settings = PlaybackDefaults(audio: audio.lowercased(), subtitles: subtitles.lowercased(), autoplay: autoplay, bitrateKbps: UInt32(bitrate) ?? 0)
                Task { await session.change(.request("defaults", target: scope, settings: settings)) }
            }.disabled(!bitrate.isEmpty && UInt32(bitrate) == nil)
        }.onChange(of: value, initial: true) { _, value in
            audio = value.audio
            subtitles = value.subtitles
            autoplay = value.autoplay
            bitrate = value.bitrateKbps == 0 ? "" : String(value.bitrateKbps)
        }
    }
}

struct DevicePane: View {
    @Environment(AppleSession.self) private var session
    @Environment(\.scenePhase) private var phase
    var history = false
    var item: CatalogItem?

    var body: some View {
        VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            if let list = session.devices {
                if history {
                    if list.history.isEmpty { Text("No recent playback.") }
                    ForEach(list.history.indices, id: \.self) { index in
                        let entry = list.history[index]
                        Text(entry.title).font(ScreenroomTheme.section)
                        Text("\(entry.userName) · \(entry.name) · \(entry.positionMs / 1000)s · \(entry.updated)")
                    }
                } else {
                    let values = list.devices.filter { item == nil || $0.canControl && $0.id != session.account?.deviceId }
                    if values.isEmpty { Text("No available devices. Open Screenroom on another device.") }
                    ForEach(values, id: \.id) { device in
                        if let item {
                            Button("\(device.name) · \(device.userName)") {
                                Task { await session.send(.request("play", target: device.id, item: item.id)) }
                            }
                        } else { DeviceRow(device: device) }
                    }
                }
            } else if session.message.isEmpty {
                CatalogSkeleton(shape: .settings, rows: 3)
            }
            Button("Refresh devices") { Task { await session.refreshDevices() } }
        }
        .disabled(session.busy)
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
    @State private var message = ""
    @State private var revoke = false

    private func send(_ operation: String, state: String = "", position: UInt32 = 0) {
        let action = DeviceAction.request(operation, target: device.id, state: state, position: position,
                                          message: operation == "stop" ? message : "", session: device.sessionId)
        Task { await session.send(action) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            let here = device.id == session.account?.deviceId
            Text("\(device.name) · \(device.userName)\(here ? " · This device" : "")").font(ScreenroomTheme.section)
            Text([device.state, device.title, device.shared ? "Shared" : ""].filter { !$0.isEmpty }.joined(separator: " · "))
            if device.userId == session.account?.me?.id {
                if session.account?.me?.householdId.isEmpty == false {
                    Button(device.shared ? "Make personal" : "Share with household") { send("share", state: device.shared ? "off" : "on") }
                    Button(device.allowControl ? "Withdraw control permission" : "Allow household control") {
                        send("allow", state: device.allowControl ? "off" : "on")
                    }
                }
                if !here {
                    Button("Revoke device") { revoke = true }
                        .alert("Sign out \(device.name)?", isPresented: $revoke) {
                            Button("Revoke", role: .destructive) { send("revoke") }
                            Button("Cancel", role: .cancel) {}
                        }
                }
            }
            if !device.sessionId.isEmpty {
                Text("\(device.positionMs / 1000)s / \(device.durationMs / 1000)s")
                if device.canControl {
                    Button(device.state == "paused" ? "Resume" : "Pause") { send(device.state == "paused" ? "resume" : "pause") }
                    Button("Back 10 seconds") { send("seek", position: UInt32(clamping: Int64(device.positionMs) - 10000)) }
                    Button("Forward 10 seconds") {
                        let target = UInt32(clamping: Int64(device.positionMs) + 10000)
                        send("seek", position: device.durationMs == 0 ? target : min(device.durationMs, target))
                    }
                }
                if device.canStop {
                    TextField("Optional stop message", text: $message)
                    Button("Stop playback") { send("stop") }.disabled(message.count > 300)
                }
            }
        }
        .onChange(of: device.sessionId) { _, _ in message = "" }
    }
}

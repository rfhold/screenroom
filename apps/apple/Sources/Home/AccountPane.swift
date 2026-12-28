import SwiftUI

struct AccountPane: View {
    @Environment(AppleSession.self) private var session
    let section: String
    let account: AccountView
    let me: AccountMember
    @State private var editingName = false
    @State private var editingHousehold = false
    @State private var approving = false
    @State private var signingOut = false
    @State private var changeServer = false
    @State private var switchingHistory = false
    @State private var leaving = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(section).font(ScreenroomTheme.section).accessibilityAddTraits(.isHeader)
            if session.busy { LoadingLabel("Updating…") }
            if !session.message.isEmpty { Text(session.message).foregroundStyle(ScreenroomTheme.error) }
            if !session.storageWarning.isEmpty { Text(session.storageWarning).foregroundStyle(ScreenroomTheme.error) }
            switch section {
            case "Profile": profile
            case "Household": household
            case "Administration":
                if me.admin { members(account.users, administrative: true) }
            case "Playback": defaults
            case "Devices", "History": DevicePane(history: section == "History")
            default: EmptyView()
            }
            if section != "Devices" && section != "History" {
                Divider()
                AccountRow("Refresh account", "arrow.clockwise") {
                    Task { await session.change(.request("view")) }
                }
            }
        }
        .disabled(session.busy)
    }

    @ViewBuilder private var profile: some View {
        AccountRow(me.name, "person.crop.circle", detail: "Edit display name") { editingName = true }
            .sheet(isPresented: $editingName) {
                NameEditor(member: me)
            }
        if me.admin { Text("Server administrator").font(ScreenroomTheme.caption) }
        if me.manager { Text("Household administrator").font(ScreenroomTheme.caption) }
        if !account.household.isEmpty {
            let target = account.sharedHistory ? "personal" : "household"
            AccountRow("Watch history", "clock", detail: account.sharedHistory ? account.household : "Personal") {
                switchingHistory = true
            }
            .alert("Use \(target) history?", isPresented: $switchingHistory) {
                Button("Switch") {
                    Task { await session.change(.request("history", enabled: !account.sharedHistory)) }
                }
                Button("Cancel", role: .cancel) {}
            }
        }
        Divider()
        approval
        if session.canChooseServer, let address = session.endpoint {
            AccountRow("Servers", "server.rack", detail: address) { changeServer = true }
                .accessibilityIdentifier("settings.servers")
                .alert("Sign out to manage servers?", isPresented: $changeServer) {
                    Button("Sign out and continue") { Task { await session.signOut(chooseServer: true) } }
                    Button("Cancel", role: .cancel) {}
                } message: {
                    Text("You can choose a different server or edit your saved list. Each server has its own sign-in.")
                }
        }
        AccountRow("Sign out", "rectangle.portrait.and.arrow.right", detail: "Switch accounts on this device") {
            signingOut = true
        }
        .accessibilityIdentifier("account.logout")
        .alert("Sign out of this device?", isPresented: $signingOut) {
            Button("Sign out", role: .destructive) { Task { await session.signOut() } }
            Button("Cancel", role: .cancel) {}
        }
    }

    private var approval: some View {
        AccountRow("Approve device", "qrcode") { approving = true }
            .sheet(isPresented: $approving) {
                AccountEdit(title: "Approve device", label: "Device code", submit: "Approve",
                            hint: "Enter the code from a device you trust. Approval grants access to your account.") {
                    await session.approve($0)
                }
            }
    }

    @ViewBuilder private var household: some View {
        let create = me.householdId.isEmpty
        if !create { Text(account.household).font(ScreenroomTheme.section) }
        if create || me.admin || me.manager {
            let title = create ? "Create household" : "Rename household"
            AccountRow(title, create ? "house" : "pencil") { editingHousehold = true }
                .sheet(isPresented: $editingHousehold) {
                    AccountEdit(title: title, label: "Household name", text: account.household) {
                        await session.change(.request(create ? "create" : "rename", value: $0))
                    }
                }
        }
        if me.admin || me.manager {
            AccountRow("Create invitation", "person.badge.plus") {
                Task { await session.change(.request("invite")) }
            }
            if !session.invitation.isEmpty {
                Text("Single-use invitation").font(ScreenroomTheme.caption)
                Text(session.invitation).font(ScreenroomTheme.body.monospaced()).privacySensitive()
                    #if !os(tvOS)
                    .textSelection(.enabled)
                    #endif
            }
        }
        if !create {
            Divider()
            Text("Members").font(ScreenroomTheme.caption).accessibilityAddTraits(.isHeader)
            members(account.members, administrative: false)
            Divider()
            AccountRow("Leave household", "rectangle.portrait.and.arrow.right") { leaving = true }
                .alert("Leave \(account.household)?", isPresented: $leaving) {
                    Button("Leave", role: .destructive) {
                        Task { await session.change(.request("move", target: me.id)) }
                    }
                    Button("Cancel", role: .cancel) {}
                }
        }
    }

    private func members(_ values: [AccountMember], administrative: Bool) -> some View {
        ForEach(values, id: \.id) { member in
            MemberRow(member: member, account: account, me: me, administrative: administrative)
        }
    }

    @ViewBuilder private var defaults: some View {
        Text("This device takes priority over personal preferences, then household defaults.")
            .font(ScreenroomTheme.caption)
        if let value = account.effective {
            Text("Audio: \(value.audio.isEmpty ? "auto" : value.audio) · Subtitles: \(value.subtitles.isEmpty ? "auto" : value.subtitles) · Autoplay: \(value.autoplay == "off" ? "off" : "on") · \(value.bitrateKbps == 0 ? "Automatic bitrate" : "\(value.bitrateKbps) kbps")")
        }
        Divider()
        if let value = account.deviceDefaults {
            DefaultsRow(title: "This device", icon: "tv", scope: "device", value: value)
        }
        if let value = account.userDefaults {
            DefaultsRow(title: "Personal", icon: "person", scope: "user", value: value)
        }
        if !me.householdId.isEmpty, me.admin || me.manager, let value = account.householdDefaults {
            DefaultsRow(title: "Household", icon: "house", scope: "household", value: value)
        }
    }
}

private struct NameEditor: View {
    @Environment(AppleSession.self) private var session
    let member: AccountMember

    var body: some View {
        AccountEdit(title: "Edit name", label: "Display name", text: member.name) {
            await session.change(.request("name", target: member.id, value: $0))
        }
    }
}

private struct MemberRow: View {
    @Environment(AppleSession.self) private var session
    @Environment(CatalogStore.self) private var catalog
    let member: AccountMember
    let account: AccountView
    let me: AccountMember
    let administrative: Bool
    @State private var showingActions = false
    @State private var editingName = false
    @State private var pending: AccountAction?
    @State private var explanation = ""

    var body: some View {
        let role = member.manager ? "Household administrator" : "Member"
        let detail = [member.admin ? "Server administrator" : "", member.householdId.isEmpty ? "" : role,
                      member.enabled ? "" : "Disabled"].filter { !$0.isEmpty }.joined(separator: " · ")
        if administrative || me.manager && !member.admin {
            AccountRow(member.name, "person", detail: detail) { showingActions = true }
                .sheet(isPresented: $showingActions) {
                    AccountSheet(title: member.name, close: "Done") {
                        if administrative {
                            AccountRow("Edit name", "pencil") { editingName = true }
                                .sheet(isPresented: $editingName) { NameEditor(member: member) }
                        }
                        householdActions
                        if administrative { serverActions }
                    }
                    .alert(explanation + "?", isPresented: Binding(get: { pending != nil }, set: {
                        if !$0 { pending = nil }
                    }), presenting: pending) { action in
                        Button("Confirm", role: .destructive) { Task { await session.change(action) } }
                        Button("Cancel", role: .cancel) {}
                    }
                }
        } else {
            Text([member.name, detail].filter { !$0.isEmpty }.joined(separator: " · "))
        }
    }

    private func confirm(_ label: String, _ icon: String, _ action: AccountAction) -> some View {
        AccountRow(label, icon) {
            explanation = "\(label) for \(member.name)"
            pending = action
        }
    }

    @ViewBuilder private var householdActions: some View {
        if !member.householdId.isEmpty {
            confirm(member.manager ? "Remove household administrator role" : "Grant household administrator role", "person.badge.key",
                    .request("manager", target: member.id, enabled: !member.manager))
            if member.id != me.id && (administrative || !member.manager) {
                confirm("Remove from household", "person.badge.minus", .request("move", target: member.id))
            }
        }
    }

    @ViewBuilder private var serverActions: some View {
        confirm(member.admin ? "Remove server administrator role" : "Grant server administrator role", "key",
                .request("admin", target: member.id, enabled: !member.admin))
        if member.id != me.id {
            confirm(member.enabled ? "Disable account" : "Enable account", "person.crop.circle.badge.checkmark",
                    .request("enabled", target: member.id, enabled: !member.enabled))
        }
        Divider()
        ForEach(account.households, id: \.id) { home in
            if member.householdId == home.id { Text("Household: \(home.displayName)") }
            else {
                confirm("Move to \(home.displayName)", "house", .request("move", target: member.id, value: home.id))
            }
        }
        Divider()
        let profile = catalog.jellyfinProfile
        if profile.known, !profile.source.isEmpty {
            Text("Jellyfin · \(profile.sources.first { $0.id == profile.source }?.displayName ?? "Selected server")")
            ForEach(profile.profiles, id: \.id) { choice in
                confirm("Link \(choice.displayName)", "link",
                        .request("profile", target: member.id, value: profile.source, profileID: choice.id))
            }
            confirm("Unlink Jellyfin profile", "link.badge.minus", .request("profile", target: member.id, value: profile.source))
        } else { Text("Select a Jellyfin server in Profile to assign a profile.") }
    }
}

private struct DefaultsRow: View {
    let title: String
    let icon: String
    let scope: String
    let value: PlaybackDefaults
    @State private var editing = false

    var body: some View {
        AccountRow(title, icon) { editing = true }
            .sheet(isPresented: $editing) {
                DefaultsEditor(title: title, scope: scope, value: value)
            }
    }
}

private struct DefaultsEditor: View {
    @Environment(AppleSession.self) private var session
    @Environment(\.dismiss) private var dismiss
    let title: String
    let scope: String
    let value: PlaybackDefaults
    @State private var audio = ""
    @State private var subtitles = ""
    @State private var autoplay = ""
    @State private var bitrate = ""

    var body: some View {
        AccountSheet(title: title) {
            Text("Leave a field blank to inherit its value. Use language tags or auto. Subtitles also accept off.")
                .font(ScreenroomTheme.caption)
            AccountField(label: "Audio language", text: $audio)
            AccountField(label: "Subtitle language", text: $subtitles)
            AccountField(label: "Bitrate in kbps", text: $bitrate)
            let invalid = !bitrate.isEmpty && UInt32(bitrate) == nil
            if invalid { Text("Enter a whole number or leave the field blank.").foregroundStyle(ScreenroomTheme.error) }
            Text("Autoplay next episode")
            HStack {
                ForEach(["", "on", "off"], id: \.self) { option in
                    Button(option.isEmpty ? "Inherit" : option.capitalized) { autoplay = option }
                        .buttonStyle(DotButtonStyle(kind: .tab, selected: autoplay == option))
                        .accessibilityAddTraits(autoplay == option ? .isSelected : [])
                }
            }
            Button("Save") {
                let settings = PlaybackDefaults(audio: audio.lowercased(), subtitles: subtitles.lowercased(),
                                                autoplay: autoplay, bitrateKbps: UInt32(bitrate) ?? 0)
                Task {
                    if await session.change(.request("defaults", target: scope, settings: settings)) { dismiss() }
                }
            }.disabled(invalid).buttonStyle(DotButtonStyle(kind: .primary))
        }.onAppear {
            audio = value.audio
            subtitles = value.subtitles
            autoplay = value.autoplay
            bitrate = value.bitrateKbps == 0 ? "" : String(value.bitrateKbps)
        }
    }
}

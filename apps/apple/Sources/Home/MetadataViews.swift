import SwiftUI
#if os(tvOS)
import CoreImage
#endif

struct CoreImage: View {
    let url: String
    var onLoad: ((Bool) -> Void)? = nil
    @Environment(CatalogStore.self) private var catalog
    @State private var artwork: Image?
    var body: some View {
        Group {
            if let artwork { artwork.resizable() }
            else if catalog.failedArtwork.contains(url) { Color.clear }
            else { DotActivity(placeholder: true).background(ScreenroomTheme.surface).accessibilityHidden(true) }
        }
        .task(id: "\(url)|\(catalog.artworkRevision)") {
            artwork = nil
            onLoad?(false)
            do {
                guard let client = catalog.client else { throw CocoaError(.fileReadUnknown) }
                let data = try await catalog.artworkLoader.load(key: "\(url)|\(catalog.artworkRevision)") { try await client.loadArtwork(url: url) }
                try Task.checkCancellation()
                #if os(macOS)
                guard let image = NSImage(data: data) else { throw CocoaError(.fileReadCorruptFile) }
                artwork = Image(nsImage: image)
                #else
                guard let image = UIImage(data: data) else { throw CocoaError(.fileReadCorruptFile) }
                let thumbnail = await image.byPreparingThumbnail(ofSize: CGSize(width: 1024, height: 1024))
                try Task.checkCancellation()
                artwork = Image(uiImage: thumbnail ?? image)
                #endif
                catalog.failedArtwork.remove(url)
                onLoad?(true)
            } catch { if !Task.isCancelled { catalog.failedArtwork.insert(url) } }
        }
    }
}

struct ProviderRow: View {
    let record: MetadataRecord
    #if os(tvOS)
    @State private var selection: ProviderReference?
    #endif
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { links }
                VStack(alignment: .leading, spacing: 0) { links }
            }
            if let rating = record.rating {
                Text("\(rating.provider) · \(record.score)\(rating.votes.map { " · \($0) votes" } ?? "")")
                    .font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                    .accessibilityLabel(record.ratingDetail)
            }
        }
        #if os(tvOS)
        .fullScreenCover(isPresented: Binding(get: { selection != nil }, set: { if !$0 { selection = nil } })) {
            if let selection, let url = providerLink(selection) {
                ProviderCode(url: url, name: selection.provider) { self.selection = nil }
            }
        }
        #endif
    }

    @ViewBuilder private var links: some View {
        ForEach(["tmdb", "imdb"], id: \.self) { key in
            if let provider = record.providers.first(where: { $0.provider.lowercased() == key && providerLink($0) != nil }),
               let url = providerLink(provider) {
                Group {
                    #if os(tvOS)
                    Button { selection = provider } label: { logo(key) }
                    #else
                    Link(destination: url) { logo(key) }
                    #endif
                }
                .buttonStyle(DotButtonStyle(kind: .link))
                .accessibilityLabel(key == "tmdb" ? "Open on TMDB" : "Open on IMDb")
                .accessibilityIdentifier("metadata.\(key)")
            }
        }
    }

    private func logo(_ key: String) -> some View {
        HStack(spacing: 6) {
            Image(key).resizable().scaledToFit()
                .frame(width: (key == "tmdb" ? 75 : 47) * ScreenroomTheme.scale, height: 24 * ScreenroomTheme.scale)
            Image(systemName: "arrow.up.right").font(.caption)
        }.fixedSize().frame(minHeight: ScreenroomTheme.controlSize)
    }
}

#if os(tvOS)
private struct ProviderCode: View {
    let url: URL
    let name: String
    let close: () -> Void
    private var code: CGImage? {
        guard let generator = CIFilter(name: "CIQRCodeGenerator") else { return nil }
        generator.setValue(Data(url.absoluteString.utf8), forKey: "inputMessage")
        guard let output = generator.outputImage else { return nil }
        return CIContext().createCGImage(output, from: output.extent)
    }
    var body: some View {
        VStack(spacing: 32) {
            if let code {
                Image(decorative: code, scale: 1).resizable().interpolation(.none).frame(width: 288, height: 288)
                    .padding(42).background(.white)
                Text("Scan to open \(name) on your phone.")
            }
            Text(url.absoluteString).font(ScreenroomTheme.caption)
            Button("Close", action: close).buttonStyle(DotButtonStyle())
        }.onExitCommand(perform: close)
    }
}
#endif

struct Portrait: View {
    let person: Credit
    let size: CGFloat
    var body: some View {
        ZStack {
            DotField()
            Text(person.name.split(separator: " ").prefix(2).compactMap(\.first).map(String.init).joined())
                .font(.system(size: size * 0.34, weight: .medium)).shadow(radius: 3)
            if let art = person.artwork, !art.url.isEmpty {
                CoreImage(url: art.url).scaledToFill().frame(width: size, height: size)
            }
        }.frame(width: size, height: size).clipShape(Circle()).accessibilityHidden(true)
    }
}

struct PeopleView: View {
    let title: String
    let people: [Credit]
    let compact: Bool
    let focus: FocusState<String?>.Binding
    let restored: String?
    let select: (Credit, String, String) -> Void
    @Environment(CatalogStore.self) private var catalog
    @State private var position: Int?
    @State private var restoredRevision: Int?
    private func target(_ index: Int) -> String { "person.\(title).\(people[index].id).\(index)" }
    var body: some View {
        if !people.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text(title).font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.cream).accessibilityAddTraits(.isHeader)
                    Spacer()
                    ForEach([-1, 1], id: \.self) { direction in
                        Button {
                            let destination = (position ?? 0) + direction * (compact ? 2 : 4)
                            position = min(people.count - 1, max(0, destination))
                        } label: {
                            Image(systemName: direction < 0 ? "chevron.left" : "chevron.right")
                                .frame(width: ScreenroomTheme.controlSize)
                        }.buttonStyle(DotButtonStyle(kind: .row))
                            .accessibilityLabel(direction < 0 ? "Previous \(title)" : "More \(title)")
                    }
                }
                CatalogRail {
                    LazyHStack(alignment: .top, spacing: ScreenroomTheme.gap) {
                        ForEach(people.indices, id: \.self) { index in
                            card(people[index], index: index).id(index)
                        }
                    }.scrollTargetLayout()
                }
                .scrollIndicators(.hidden)
                .scrollPosition(id: $position, anchor: .leading)
                .onChange(of: catalog.navigationRestorationRevision, initial: true) { _, revision in
                    if restoredRevision != revision, let restored,
                       let index = people.indices.first(where: { target($0) == restored }) {
                        position = index
                    }
                }
            }.id("row.\(title)")
            #if os(tvOS)
            .focusSection()
            #endif
        }
    }

    private func card(_ person: Credit, index: Int) -> some View {
        let key = target(index)
        return Button { select(person, "row.\(title)", key) } label: {
            VStack(alignment: .leading, spacing: 5) {
                Portrait(person: person, size: compact ? 84 : 104 * ScreenroomTheme.scale).padding(.bottom, 6)
                Text(person.name).font((compact ? ScreenroomTheme.caption : ScreenroomTheme.body).weight(.semibold))
                if !person.role.isEmpty {
                    Text(person.role).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                }
                if person.artwork?.kind == "character still" { Text("Character still").font(.caption2).foregroundStyle(.secondary) }
            }
            .multilineTextAlignment(.leading)
            .frame(width: compact ? 105 : ScreenroomTheme.personWidth, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true).padding(6)
        }
        .buttonStyle(DotButtonStyle(kind: .row))
        .focused(focus, equals: key)
        .onAppear {
            let revision = catalog.navigationRestorationRevision
            guard restored == key, restoredRevision != revision else { return }
            restoredRevision = revision
            position = index
            focus.wrappedValue = key
        }
        .accessibilityHint("Search titles with \(person.name)")
        .accessibilityIdentifier("person.\(title).\(person.id)")
    }
}

struct JellyfinProfileView<SearchPane: View>: View {
    @Environment(CatalogStore.self) private var catalog
    @Environment(AppleSession.self) private var session
    @Bindable var profile: JellyfinProfileStore
    let width: CGFloat
    let back: () -> Void
    @ViewBuilder let searchPane: () -> SearchPane
    @State private var section = "Profile"
    @State private var confirmingUnlink = false
    @FocusState private var focus: String?
    private enum Action { case load(String?), change(String?) }
    @State private var action = Action.load(nil)
    @State private var operationID = 0
    private func request(_ action: Action) {
        guard !profile.busy else { return }
        self.action = action
        operationID += 1
    }
    private var progressLabel: String {
        switch action {
        case .load: "Loading Jellyfin profile…"
        case .change(nil): "Unlinking Jellyfin profile…"
        case .change: "Saving Jellyfin profile…"
        }
    }
    var body: some View {
        Group {
            if width >= 860 {
                HStack(alignment: .top, spacing: width * 0.055) {
                    ScrollView { categories }.frame(width: min(360 * ScreenroomTheme.scale, width * 0.29))
                        #if os(tvOS) || os(macOS)
                        .focusSection()
                        #endif
                    ScrollView { pane }.id(section)
                        #if os(tvOS) || os(macOS)
                        .focusSection()
                        #endif
                }
                .padding(.top, 32 * ScreenroomTheme.scale)
                .padding(.horizontal, 44)
                .frame(maxWidth: 1160 * ScreenroomTheme.scale)
            } else {
                VStack(spacing: 12) {
                    HStack {
                        Button(action: back) { Image(systemName: "chevron.left") }
                            .accessibilityLabel("Back").accessibilityIdentifier("settings.back")
                        Text("Settings").font(ScreenroomTheme.section).accessibilityIdentifier("page.title")
                        Spacer()
                        Menu {
                            sectionChoices
                        } label: {
                            Label(section, systemImage: "chevron.up.chevron.down")
                        }
                        .accessibilityIdentifier("settings.sections")
                    }.padding(.horizontal, 16)
                    ScrollView { pane.padding(.horizontal, 16) }.id(section)
                }
            }
        }
        .onAppear { focus = "settings.back" }
        .task(id: operationID) {
            guard session.canLink else { return }
            switch action {
            case let .load(target): await profile.load(client: catalog.profileClient, target: target)
            case let .change(selected): await profile.change(client: catalog.profileClient, profile: selected)
            }
        }
        .onDisappear {
            profile.deactivate()
            action = .load(nil)
        }
    }

    private var categories: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Settings").font(ScreenroomTheme.heading).foregroundStyle(ScreenroomTheme.bright)
                .accessibilityAddTraits(.isHeader).accessibilityIdentifier("page.title")
            Button(action: back) { row("Back", icon: "chevron.left") }
                .buttonStyle(DotButtonStyle(kind: .row))
                .focused($focus, equals: "settings.back")
                .accessibilityIdentifier("settings.back")
            sectionChoices
        }
    }

    @ViewBuilder private var sectionChoices: some View {
        Group {
            category("Profile", "person.fill", "profiles")
            if session.account != nil {
                category("Household", "person.3.fill", "household")
                category("Playback", "play.rectangle.fill", "playback")
                category("Devices", "tv", "devices")
                category("History", "clock.fill", "history")
                if session.account?.me?.admin == true { category("Administration", "person.badge.key.fill", "admin") }
            }
            category("Search", "magnifyingglass", "search")
        }
    }

    private func category(_ name: String, _ icon: String, _ id: String) -> some View {
        Button { section = name } label: { row(name, icon: icon, selected: section == name) }
            .buttonStyle(DotButtonStyle(kind: .row, selected: section == name))
            .accessibilityAddTraits(section == name ? .isSelected : [])
            .accessibilityIdentifier("settings.\(id)")
    }

    private var pane: some View {
        VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            if section == "Search" { searchPane() }
            else {
                if let account = session.account, let me = account.me {
                    AccountPane(section: section, account: account, me: me)
                }
                if section == "Profile" && session.canLink { profilePane }
            }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background(ScreenroomTheme.raised, in: RoundedRectangle(cornerRadius: ScreenroomTheme.radius))
    }

    private func row(_ title: String, icon: String, value: String = "", selected: Bool = false) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon).frame(width: 22 * ScreenroomTheme.scale).accessibilityHidden(true)
            Text(title).multilineTextAlignment(.leading)
            Spacer(minLength: 0)
            if !value.isEmpty {
                Text(value).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.status)
                    .multilineTextAlignment(.trailing)
            }
            if selected { SelectionDot() }
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
        .frame(maxWidth: .infinity, minHeight: ScreenroomTheme.controlSize)
        .contentShape(Rectangle())
    }

    private func groupTitle(_ title: String) -> some View {
        Text(title).font(ScreenroomTheme.caption.weight(.semibold)).foregroundStyle(ScreenroomTheme.muted)
            .padding(.leading, 12).padding(.top, 18).accessibilityAddTraits(.isHeader)
    }

    private var profilePane: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !catalog.persistenceWarning.isEmpty {
                groupTitle("On this device")
                Text(catalog.persistenceWarning).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.error)
                    .padding(.horizontal, 12).accessibilityIdentifier("settings.warning")
                Button { catalog.retrySettingsSave() } label: {
                    row("Save current settings", icon: "arrow.clockwise")
                }.buttonStyle(DotButtonStyle(kind: .row)).accessibilityIdentifier("settings.retry")
            }
            Text("Jellyfin profile").font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.bright)
                .padding(.leading, 12).accessibilityAddTraits(.isHeader)
            Text(session.account?.sharedHistory == true ? "This link applies to the shared household profile." : "Link a profile to resume across devices.")
                .font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted).padding(.horizontal, 12)
            if profile.busy {
                LoadingLabel(progressLabel).padding(12)
                if profile.sources.isEmpty { CatalogSkeleton(shape: .settings, rows: 3) }
            }
            if !profile.error.isEmpty {
                Text(profile.error).foregroundStyle(ScreenroomTheme.error).padding(.horizontal, 12)
                Button { request(.load(nil)) } label: {
                    row("Check linked profile", icon: "arrow.clockwise")
                }
                .disabled(profile.busy)
                .accessibilityIdentifier("settings.retryProfile")
            }
            if !profile.status.isEmpty {
                Text(profile.status).foregroundStyle(ScreenroomTheme.status).padding(.horizontal, 12)
            }
            if !profile.sources.isEmpty {
                groupTitle("Server")
                ForEach(profile.sources, id: \.id) { server in
                    let current = server.id == profile.source
                    if current {
                        row(server.displayName, icon: "desktopcomputer", value: "Current")
                            .accessibilityElement(children: .combine)
                            .accessibilityAddTraits(.isSelected)
                    } else {
                        Button { request(.load(server.id)) } label: {
                            row(server.displayName, icon: "desktopcomputer", value: "Switch")
                        }
                        .disabled(profile.busy)
                        .accessibilityIdentifier("settings.server.\(server.id)")
                    }
                }
                profiles
            } else if !profile.busy && profile.error.isEmpty {
                Text("No Jellyfin servers are available.").padding(12)
            }
        }
        .buttonStyle(DotButtonStyle(kind: .row))
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        #if os(tvOS) || os(macOS)
        .onMoveCommand { direction in
            if direction == .left { focus = "settings.back" }
        }
        #endif
    }

    @ViewBuilder private var profiles: some View {
        if profile.known {
            groupTitle("Profiles")
            if profile.link == nil || !profile.profiles.contains(where: { $0.id == profile.link?.jellyfinUserId }) {
                Text(profile.currentProfile).foregroundStyle(ScreenroomTheme.status).padding(.horizontal, 12)
            }
            if profile.profiles.isEmpty {
                Text("No Jellyfin profiles are available to link.").padding(12)
            }
            ForEach(profile.profiles, id: \.id) { choice in
                let linked = profile.link?.jellyfinUserId == choice.id
                let selected = profile.selected == choice.id
                Button { profile.selected = choice.id } label: {
                    row(choice.displayName, icon: "person.fill", value: linked ? "Linked" : selected ? "Selected" : "",
                        selected: selected)
                }
                .buttonStyle(DotButtonStyle(kind: .row, selected: selected))
                .accessibilityAddTraits(selected ? .isSelected : [])
                .accessibilityIdentifier("settings.profile.\(choice.id)")
                if selected && !linked {
                    Button { request(.change(choice.id)) } label: {
                        row("Link profile", icon: "slider.horizontal.3", value: choice.displayName)
                    }.accessibilityIdentifier("settings.link")
                }
            }
            if profile.link != nil {
                ScreenroomTheme.hairline.frame(height: 1).padding(12)
                Button { confirmingUnlink = true } label: {
                    row("Unlink profile", icon: "delete.left.fill")
                }.accessibilityIdentifier("settings.unlink")
                .alert("Unlink \(profile.currentProfile)?", isPresented: $confirmingUnlink) {
                    Button("Unlink", role: .destructive) { request(.change(nil)) }
                    Button("Cancel", role: .cancel) {}
                } message: {
                    Text(session.account?.sharedHistory == true
                         ? "This disconnects the Jellyfin profile for everyone using household history."
                         : "Screenroom will stop using this profile for your watch history.")
                }
            }
        }
    }
}

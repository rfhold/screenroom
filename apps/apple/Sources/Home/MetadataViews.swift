import SwiftUI

struct CoreImage: View {
    let url: String
    var onLoad: ((Bool) -> Void)? = nil
    @Environment(CatalogStore.self) private var catalog
    @State private var artwork: Image?
    var body: some View {
        Group {
            if let artwork { artwork.resizable() }
            else { Color.clear }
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
    @State private var expanded = false
    private var score: String { record.score }
    private var ratingDetail: String { record.ratingDetail }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { expanded.toggle() } label: {
                Label(expanded ? "Hide details" : "Rating and sources", systemImage: expanded ? "chevron.up" : "chevron.down")
                    .font(ScreenroomTheme.caption)
            }
            .buttonStyle(DotButtonStyle(kind: .link))
            .accessibilityLabel(expanded ? "Hide rating and sources" : "Show rating and sources")
            .accessibilityIdentifier("metadata.info")
            if expanded {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 12) { providerReferences }
                    VStack(alignment: .leading, spacing: 4) { providerReferences }
                }
                VStack(alignment: .leading, spacing: 4) {
                    Text(ratingDetail)
                    if !record.retrievedAt.isEmpty { Text("Metadata retrieved: \(record.retrievedAt)") }
                    if !record.date.isEmpty { Text("Provider date: \(record.date)") }
                    ForEach(Array(record.providers.enumerated()), id: \.offset) { _, provider in
                        Text("\(provider.provider): \(providerStatus(provider.status))")
                    }
                }
                .font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                .accessibilityElement(children: .combine).accessibilityIdentifier("metadata.disclosure")
            }
        }
    }

    @ViewBuilder private var providerReferences: some View {
        ForEach(Array(record.providers.enumerated()), id: \.offset) { _, provider in
            Group {
                if let url = externalURL(provider.url) {
                    Link(destination: url) { providerLabel(provider, linked: true) }
                } else { providerLabel(provider, linked: false) }
            }
            .buttonStyle(DotButtonStyle(kind: .link))
            .accessibilityLabel("\(provider.provider): \(providerStatus(provider.status))\(record.rating?.provider.lowercased() == provider.provider.lowercased() ? "; user rating \(score)" : "")")
        }
        if let rating = record.rating, !record.providers.contains(where: { $0.provider.lowercased() == rating.provider.lowercased() }) {
            Text("\(rating.provider) · \(score)").font(.caption)
        }
    }

    private func providerLabel(_ provider: ProviderReference, linked: Bool) -> some View {
        HStack(spacing: 6) {
            Text(provider.provider).underline(linked)
            if record.rating?.provider.lowercased() == provider.provider.lowercased() {
                Text(score).foregroundStyle(ScreenroomTheme.status)
            }
            if provider.status == "unavailable" || provider.status == "unverified" {
                Text(providerStatus(provider.status)).foregroundStyle(.secondary)
            }
        }
        .font(.caption).frame(minHeight: ScreenroomTheme.controlSize)
    }
}

struct PeopleView: View {
    let title: String
    let people: [Credit]
    @State private var expanded = false
    var body: some View {
        if !people.isEmpty {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(title).font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.bright).accessibilityAddTraits(.isHeader)
                Spacer()
                if people.count > 8 {
                    Button(expanded ? "Show less" : "Show all \(people.count)") { expanded.toggle() }
                        .frame(minHeight: ScreenroomTheme.controlSize)
                        .accessibilityLabel(expanded ? "Show fewer \(title)" : "Show all \(title)")
                }
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: ScreenroomTheme.personWidth - 12, maximum: ScreenroomTheme.personWidth + 24), spacing: 16, alignment: .top)], alignment: .leading, spacing: 24) {
                ForEach(Array(people.prefix(expanded ? people.count : 8).enumerated()), id: \.offset) { _, person in
                    VStack(alignment: .leading, spacing: 5) {
                        ZStack {
                            ScreenroomTheme.surface
                            Text(person.name.split(separator: " ").prefix(2).compactMap(\.first).map(String.init).joined())
                                .font(.title2.weight(.medium))
                            if let art = person.artwork {
                                CoreImage(url: art.url).scaledToFill()
                            }
                        }
                        .frame(width: ScreenroomTheme.personWidth - 12, height: ScreenroomTheme.personWidth - 12)
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                        .accessibilityHidden(true)
                        Text(person.name).font(ScreenroomTheme.body.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
                        Text(person.role).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted).fixedSize(horizontal: false, vertical: true)
                        if person.artwork?.kind == "character still" { Text("Character still").font(.caption2).foregroundStyle(.secondary) }
                    }.frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
                    #if os(tvOS)
                    .focusable()
                    #endif
                }
            }
        }
        }
    }
}

struct JellyfinProfileView: View {
    @Environment(CatalogStore.self) private var catalog
    @Bindable var profile: JellyfinProfileStore
    let width: CGFloat
    let back: () -> Void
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
                    categories.frame(width: min(360 * ScreenroomTheme.scale, width * 0.29))
                        #if os(tvOS) || os(macOS)
                        .focusSection()
                        #endif
                    ScrollView { profilePane }
                        #if os(tvOS) || os(macOS)
                        .focusSection()
                        #endif
                }
                .padding(.top, 32 * ScreenroomTheme.scale)
                .padding(.horizontal, 44)
                .frame(maxWidth: 1160 * ScreenroomTheme.scale)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 22) {
                        categories
                        profilePane
                    }.padding(16)
                }
            }
        }
        .onAppear { focus = "settings.back" }
        .task(id: operationID) {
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
            row("Profile", icon: "person.fill", selected: true)
                .accessibilityAddTraits([.isSelected, .isHeader])
        }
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
        .frame(maxWidth: .infinity, minHeight: 48 * ScreenroomTheme.scale)
        .contentShape(Rectangle())
    }

    private func groupTitle(_ title: String) -> some View {
        Text(title).font(ScreenroomTheme.caption.weight(.semibold)).foregroundStyle(ScreenroomTheme.muted)
            .padding(.leading, 12).padding(.top, 18).accessibilityAddTraits(.isHeader)
    }

    private var profilePane: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Jellyfin profile").font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.bright)
                .padding(.leading, 12).accessibilityAddTraits(.isHeader)
            Text("Link a profile to resume across devices. This doesn’t sign you in.")
                .font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted).padding(.horizontal, 12)
            if profile.busy { LoadingLabel(progressLabel).padding(12) }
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
                Button { request(.change(nil)) } label: {
                    row("Unlink profile", icon: "delete.left.fill")
                }.accessibilityIdentifier("settings.unlink")
            }
        }
    }
}

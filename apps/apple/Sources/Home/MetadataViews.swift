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
    @FocusState private var infoFocused: Bool
    private var score: String { record.score }
    private var ratingDetail: String { record.ratingDetail }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { expanded.toggle() } label: {
                Label(expanded ? "Hide details" : "Rating and sources", systemImage: expanded ? "chevron.up" : "chevron.down").font(.callout)
                    .padding(.horizontal, 8).frame(minHeight: ScreenroomTheme.controlSize)
                    .background(infoFocused ? Color.white.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 8))
                    .contentShape(RoundedRectangle(cornerRadius: 8))
            }
            #if os(tvOS)
            .buttonStyle(.card)
            #endif
            .focused($infoFocused)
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
                .font(.caption).foregroundStyle(.secondary)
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
            #if os(tvOS)
            .buttonStyle(.card)
            #else
            .buttonStyle(.plain)
            #endif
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
                Text(score).foregroundStyle(.secondary)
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
                Text(title).font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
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
                        Text(person.name).font(.callout.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
                        Text(person.role).font(.callout).foregroundStyle(ScreenroomTheme.muted).fixedSize(horizontal: false, vertical: true)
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
    private enum Action { case load(String?), change(String?) }
    @State private var action = Action.load(nil)
    @State private var operationID = 0
    private func request(_ action: Action) {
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
        VStack(alignment: .leading, spacing: 12) {
            Text("Screenroom uses the linked Jellyfin profile for watch progress. This does not sign you in.").font(.caption).foregroundStyle(.secondary)
            if profile.busy { ProgressView(progressLabel) }
            if !profile.error.isEmpty {
                Text(profile.error)
                Button("Retry") { request(.load(nil)) }.disabled(profile.busy)
                    .accessibilityLabel("Retry checking the Jellyfin profile")
            }
            if !profile.status.isEmpty { Text(profile.status).foregroundStyle(.secondary) }
            if !profile.sources.isEmpty {
                Picker("Jellyfin source", selection: Binding(get: { profile.source }, set: { request(.load($0)) })) {
                    ForEach(profile.sources, id: \.id) { Text($0.displayName).tag($0.id) }
                }.disabled(profile.busy)
                Text("Current profile: \(profile.currentProfile)")
                Picker("Profile", selection: $profile.selected) {
                    if !profile.profiles.contains(where: { $0.id == profile.selected }) { Text("Choose a profile").tag(profile.selected) }
                    ForEach(profile.profiles, id: \.id) { Text($0.displayName).tag($0.id) }
                }.disabled(profile.busy || !profile.known || profile.profiles.isEmpty)
                if profile.known && profile.profiles.isEmpty { Text("No Jellyfin profiles are available to link.") }
                Button("Save profile") { request(.change(profile.selected)) }
                    .disabled(profile.busy || !profile.known || !profile.profiles.contains { $0.id == profile.selected })
                Button("Unlink profile") { request(.change(nil)) }
                    .disabled(profile.busy || !profile.known || profile.link == nil)
            } else if !profile.busy && profile.error.isEmpty { Text("No Jellyfin sources are available.") }
        }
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
}

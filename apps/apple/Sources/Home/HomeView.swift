import SwiftUI

#if os(tvOS)
private struct TVSidebarStyle: ButtonStyle {
    @Environment(\.isFocused) private var focused
    var selected = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(focused ? ScreenroomTheme.content : selected ? ScreenroomTheme.accent : ScreenroomTheme.muted)
            .background(focused ? ScreenroomTheme.cream : selected ? ScreenroomTheme.accent.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 10))
    }
}
#endif

private struct CompactNavigationStyle: ButtonStyle {
    let focused: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .frame(minWidth: ScreenroomTheme.controlSize, minHeight: ScreenroomTheme.controlSize)
            .contentShape(Rectangle())
            .background(focused || configuration.isPressed ? Color.white.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(focused ? ScreenroomTheme.cream : .clear, lineWidth: 3))
    }
}

struct HomeView: View {
    private struct Origin {
        var screen = "Home"
        var library = "all"
        var path: [CatalogItem] = []
        var depths: [Int] = []
    }

    @State private var catalog: CatalogStore
    @State private var refresh = 0
    @State private var completedRefresh = 0
    @State private var navigationTask: Task<Void, Never>?
    @State private var failedOpen: CatalogItem?
    @State private var navigationGeneration = 0
    @State private var expanded = false
    @State private var screen = "Home"
    @State private var library = "all"
    @State private var path: [CatalogItem] = []
    @State private var previousDepths: [Int] = []
    @State private var query = ""
    @State private var settled: CatalogNavigationKey?
    @State private var options = SearchOptions()
    @State private var settings = false
    @State private var status = ""
    @State private var searchOrigin = Origin()
    @State private var profileOrigin = Origin()
    @State private var opening: String?
    @State private var pageFocus: String?
    @State private var returnFromPlayer = false
    @State private var playback: NativePlayback?
    @State private var playbackTitle = ""
    @FocusState private var navigationFocus: String?
    @FocusState private var sidebarToggleFocused: Bool

    init() {
        let store = CatalogStore()
        _catalog = State(initialValue: store)
        let saved = store.preferences ?? defaultSettings()
        let types = saved.types ?? SearchTypes(movie: true, series: true, episode: false)
        let methods = saved.methods ?? SearchMethods(titleOnly: false, text: true, fuzzy: true, semantic: true)
        _options = State(initialValue: SearchOptions(source: saved.source, types: Set([(types.movie, "Movie"), (types.series, "Series"), (types.episode, "Episode")].filter { $0.0 }.map { $0.1 }), methods: Set([(methods.text, "text"), (methods.fuzzy, "fuzzy"), (methods.semantic, "semantic")].filter { $0.0 }.map { $0.1 }), titleOnly: methods.titleOnly))
        let savedLibrary = saved.scope?.libraryId ?? ""
        _library = State(initialValue: savedLibrary.isEmpty ? "all" : savedLibrary)
        _screen = State(initialValue: savedLibrary.isEmpty ? "Home" : "Library")
    }

    private func saveSettings() {
        catalog.save(options: options, library: library)
    }

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < 600
            Group {
                if let playback {
                    NativePlaybackView(playback: playback, title: playbackTitle) {
                        self.playback = nil
                        returnFromPlayer = true
                        catalog.invalidate()
                        refresh += 1
                    }
                } else if compact {
                    VStack(spacing: 0) {
                        content(compact: true, width: geometry.size.width - 32)
                        if expanded {
                            ScrollView {
                                VStack(alignment: .leading, spacing: 6) {
                                    libraryButtons
                                    Divider()
                                    refreshButton
                                }.padding(.horizontal, 16)
                            }
                            .frame(maxHeight: min(geometry.size.height * 0.45, 380))
                            .background(ScreenroomTheme.sidebar)
                        }
                        bottomBar
                    }
                } else {
                    HStack(alignment: .top, spacing: 0) {
                        sidebar
                        content(compact: false, width: geometry.size.width - (expanded ? 264 : 100) - ScreenroomTheme.inset * 2)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(ScreenroomTheme.content)
        }
        .preferredColorScheme(.dark)
        .tint(ScreenroomTheme.cream)
        .environment(catalog)
        .task(id: "\(catalog.scope.sourceId)|\(screen)|\(library)|\(path.last?.id ?? "")|\(refresh)|\(query)|\(options)|\(catalog.jellyfinProfile.revision)") {
            let requested = viewKey
            let requestedRefresh = refresh
            let refreshing = requestedRefresh > completedRefresh
            if refreshing { status = "" }
            if requested.screen == "Search" && requested.itemID.isEmpty { settled = nil }
            let accepted = await catalog.visit(requested, options: options, forceBootstrap: refreshing)
            if accepted && requested == viewKey {
                if screen == "Search" && path.isEmpty { settled = requested }
                if returnFromPlayer {
                    returnFromPlayer = false
                    navigationFocus = "detail.play"
                } else if !path.isEmpty && catalog.navigationMemory.focus(for: requested) == nil {
                    navigationFocus = firstDetailControl
                }
            }
            if refreshing && !Task.isCancelled {
                completedRefresh = requestedRefresh
                if catalog.error.isEmpty { status = "Catalog refreshed." }
            }
        }
        .onChange(of: catalog.capabilities) { _, capabilities in
            if let capabilities { options.reconcile(capabilities, preferences: catalog.preferences) }
        }
        .onChange(of: library) { _, _ in saveSettings() }
        .onChange(of: viewKey) { _, _ in
            if opening != nil || failedOpen != nil { setPath(path) }
        }
        .onChange(of: catalog.jellyfinProfile.revision) { _, _ in
            navigationGeneration += 1
            navigationTask?.cancel()
            opening = nil
            failedOpen = nil
            searchOrigin.path = []
            searchOrigin.depths = []
            profileOrigin.path = []
            profileOrigin.depths = []
            if let playback { Task { await playback.close(reason: "profile_changed") } }
        }
        .onDisappear {
            navigationGeneration += 1
            navigationTask?.cancel()
            if let playback {
                #if os(iOS)
                // The fullscreen presenter stops a true unmount without treating a cover as exit.
                if !playback.presentation.fullscreen { Task { await playback.close(reason: "unmount") } }
                #else
                Task { await playback.close(reason: "unmount") }
                #endif
            }
        }
        #if os(tvOS) || os(macOS)
        .onExitCommand {
            guard playback == nil else { return }
            if opening != nil { setPath(path) }
            else if expanded { expanded = false }
            else if !path.isEmpty { backToParent() }
            else if settings && screen == "Search" { settings = false; navigationFocus = "search.options" }
            else if screen == "Search" { restore(searchOrigin) }
            else if screen == "Jellyfin profile" { restore(profileOrigin) }
            else if screen != "Home" { go("Home") }
        }
        #endif
    }

    private func setPath(_ value: [CatalogItem]) {
        opening = nil
        pageFocus = nil
        failedOpen = nil
        navigationGeneration += 1
        navigationTask?.cancel()
        path = value
        previousDepths.removeAll { $0 >= value.count }
    }

    private func backToParent() {
        setPath(Array(path.prefix(previousDepths.last ?? max(0, path.count - 1))))
    }

    private var origin: Origin {
        Origin(screen: screen, library: library, path: path, depths: previousDepths)
    }

    private func restore(_ origin: Origin) {
        expanded = false
        library = origin.library
        screen = origin.screen
        previousDepths = origin.depths
        setPath(origin.path)
    }

    private var firstDetailControl: String {
        guard let title = catalog.detail else { return "navigation.back" }
        if title.kind == "Movie" || title.kind == "Episode" { return "detail.play" }
        if let first = catalog.children.first { return "card.\(first.id)" }
        return "navigation.back"
    }

    private func reload() {
        setPath(path)
        catalog.invalidate()
        refresh += 1
    }

    private func go(_ destination: String) {
        if destination == "Jellyfin profile" && screen != destination { profileOrigin = origin }
        if destination == "Home" { library = "all" }
        expanded = false
        screen = destination
        setPath([])
        status = ""
    }

    private func open(_ item: CatalogItem, row: String? = nil) {
        if failedOpen?.id != item.id || row != nil {
            catalog.navigationMemory.remember(viewKey, anchor: row ?? item.id, focus: cardFocus(item, row: row))
        }
        expanded = false
        opening = item.title
        failedOpen = nil
        catalog.error = ""
        navigationGeneration += 1
        let current = navigationGeneration
        let originKey = viewKey
        let profile = catalog.jellyfinProfile.revision
        navigationTask?.cancel()
        navigationTask = Task {
            do {
                let ancestors = try await catalog.ancestors(for: item.id)
                try Task.checkCancellation()
                guard current == navigationGeneration, originKey == viewKey,
                      profile == catalog.jellyfinProfile.revision else { return }
                previousDepths.append(path.count)
                setPath(ancestors)
            } catch {
                if !Task.isCancelled && current == navigationGeneration && originKey == viewKey &&
                    profile == catalog.jellyfinProfile.revision {
                    opening = nil
                    failedOpen = item
                }
            }
        }
    }

    private func startSearch() {
        if screen != "Search" {
            searchOrigin = screen == "Jellyfin profile" ? Origin() : origin
        }
        query = ""
        settled = nil
        settings = false
        options.source = "all"
        options.titleOnly = false
        options.methods = Set(catalog.capabilities?.methods.filter { $0 != "title_only" } ?? ["text", "fuzzy", "semantic"])
        saveSettings()
        go("Search")
    }

    private func menuButton(_ title: String, _ icon: String, libraryID: String? = nil, testName: String? = nil, bottom: Bool = false, action: @escaping () -> Void) -> some View {
        let selected = libraryID.map { screen == "Library" && library == $0 } ?? (screen == title)
        let identifier = "menu.\(testName ?? title)"
        let caption = title == "Jellyfin profile" ? "Profile" : title
        #if os(tvOS)
        return tvSidebarRow(caption, icon, selected: selected, action: action)
            .accessibilityLabel(title)
            .accessibilityValue(selected ? "Selected" : "Not selected")
            .accessibilityIdentifier(identifier)
        #else
        return Button(action: action) {
            Group {
                if expanded && !bottom {
                    HStack(spacing: 12) {
                        Image(systemName: icon).frame(width: 24)
                        Text(caption).font(.body).multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                    }.padding(.horizontal, 12)
                } else {
                    VStack(spacing: 4) {
                        Image(systemName: icon).font(.title3)
                        Text(caption).font(.caption).lineLimit(2)
                    }.padding(.vertical, 6)
                }
            }
            .frame(maxWidth: .infinity, minHeight: ScreenroomTheme.controlSize)
            .foregroundStyle(selected ? ScreenroomTheme.accent : ScreenroomTheme.muted)
            .background(selected ? ScreenroomTheme.accent.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(CompactNavigationStyle(focused: navigationFocus == identifier))
        .focused($navigationFocus, equals: identifier)
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(identifier)
        #if os(macOS)
        .help(title)
        #endif
        #endif
    }

    private var libraryButtons: some View {
        Group {
            Text("Libraries").font(.headline).accessibilityAddTraits(.isHeader).padding(12)
            menuButton("All libraries", "square.grid.2x2", libraryID: "all") { library = "all"; go("Library") }
            ForEach(catalog.libraries.filter { $0.id != "all" }, id: \.id) { value in
                menuButton(value.title, "rectangle.stack", libraryID: value.id) {
                    library = value.id
                    go("Library")
                }
            }
        }
    }

    private var refreshButton: some View {
        Button("Refresh", systemImage: "arrow.clockwise") { reload() }
            .frame(minHeight: ScreenroomTheme.controlSize)
            .padding(.horizontal, 12)
    }

    private var bottomBar: some View {
        HStack(spacing: 2) {
            menuButton("Home", "house", bottom: true) { go("Home") }
            menuButton("Search", "magnifyingglass", testName: "Search titles", bottom: true) { startSearch() }
            Button { expanded.toggle() } label: {
                VStack(spacing: 4) {
                    Image(systemName: "square.grid.2x2").font(.title3)
                    Text("Libraries").font(.caption).lineLimit(2)
                }.frame(maxWidth: .infinity, minHeight: ScreenroomTheme.controlSize)
                    .foregroundStyle(expanded || screen == "Library" ? ScreenroomTheme.accent : ScreenroomTheme.muted)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(expanded ? "Collapse sidebar" : "Expand sidebar")
            .accessibilityHint("Libraries and refresh")
            .accessibilityIdentifier("sidebar.toggle")
            menuButton("Jellyfin profile", "person.crop.circle", bottom: true) { go("Jellyfin profile") }
        }
        .padding(6).background(ScreenroomTheme.sidebar)
    }

    #if os(tvOS)
    private func tvSidebarRow(_ title: String, _ icon: String, selected: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Group {
                if expanded {
                    HStack(spacing: 12) {
                        Image(systemName: icon).frame(width: 28)
                        Text(title).font(.system(size: 23, weight: .medium)).lineLimit(2)
                        Spacer(minLength: 0)
                    }.padding(.horizontal, 12)
                } else {
                    VStack(spacing: 5) {
                        Image(systemName: icon)
                        Text(title).font(.system(size: 18, weight: .medium)).lineLimit(2)
                    }
                }
            }
            .font(.system(size: 24, weight: .medium))
            .frame(maxWidth: .infinity, minHeight: expanded ? 60 : 80)
            .contentShape(Rectangle())
        }
        .buttonStyle(TVSidebarStyle(selected: selected))
        .accessibilityLabel(title)
    }

    #endif

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                sidebarToggle
                if expanded {
                    Text("Screenroom").font(.headline)
                    Spacer(minLength: 0)
                }
            }
            .frame(maxWidth: .infinity)
            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    menuButton("Home", "house") { go("Home") }
                    menuButton("Search", "magnifyingglass", testName: "Search titles") { startSearch() }
                    if !expanded {
                        menuButton("Libraries", "square.grid.2x2", libraryID: library, testName: "All libraries") { expanded = true }
                    }
                    menuButton("Jellyfin profile", "person.crop.circle") { go("Jellyfin profile") }
                    if expanded {
                        Divider().padding(.vertical, 8)
                        libraryButtons
                    }
                }
            }
            if expanded {
                VStack(alignment: .leading, spacing: 6) {
                    Divider().padding(.bottom, 6)
                    #if os(tvOS)
                    tvSidebarRow("Refresh", "arrow.clockwise") { reload() }
                    #else
                    refreshButton
                    #endif
                }
            }
        }
        .padding(8)
        .frame(width: expanded ? 264 : 100)
        .frame(maxHeight: .infinity, alignment: .topLeading)
        .background(ScreenroomTheme.sidebar)
        #if os(tvOS) || os(macOS)
        .focusSection()
        #endif
    }

    private var sidebarToggle: some View {
        Button { expanded.toggle() } label: {
            Group {
                if expanded {
                    Image(systemName: "sidebar.left")
                } else {
                    Canvas { context, size in
                        context.scaleBy(x: size.width / 128, y: size.height / 128)
                        for column in 0..<5 {
                            for row in 0..<(5 - column) {
                                let x = CGFloat(32 + column * 18)
                                let y = CGFloat(28 + column * 9 + row * 18)
                                let dot = CGRect(x: x - 7.7, y: y - 7.7, width: 15.4, height: 15.4)
                                let color = column == 4
                                    ? Color(red: 1, green: 0.478, blue: 0.412)
                                    : Color(red: 0.980, green: 0.961, blue: 0.922)
                                context.fill(Path(ellipseIn: dot), with: .color(color))
                            }
                        }
                    }
                    .frame(width: 40, height: 40)
                }
            }
                .font(.system(size: 26, weight: .medium)).foregroundStyle(ScreenroomTheme.cream)
                .frame(width: ScreenroomTheme.controlSize, height: ScreenroomTheme.controlSize)
        }
        #if os(tvOS)
        .buttonStyle(CompactNavigationStyle(focused: sidebarToggleFocused))
        .focused($sidebarToggleFocused)
        #else
        .buttonStyle(CompactNavigationStyle(focused: navigationFocus == "sidebar.toggle"))
        .focused($navigationFocus, equals: "sidebar.toggle")
        #endif
        .accessibilityLabel(expanded ? "Collapse sidebar" : "Expand sidebar")
        .accessibilityIdentifier("sidebar.toggle")
        #if os(macOS)
        .help(expanded ? "Collapse sidebar" : "Expand sidebar")
        #endif
    }

    private var viewKey: CatalogNavigationKey {
        CatalogNavigationKey(screen: screen, library: library, itemID: path.last?.id ?? "",
            query: screen == "Search" ? query : "", source: options.source,
            types: options.types.sorted(), methods: options.methods.sorted(), titleOnly: options.titleOnly,
            sourceID: catalog.scope.sourceId)
    }

    private func content(compact: Bool, width: CGFloat) -> some View {
        ScrollViewReader { restorationReader in
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                if !status.isEmpty { Text(status).foregroundStyle(.secondary).accessibilityIdentifier("refresh.status") }
                if !catalog.persistenceWarning.isEmpty {
                    Text(catalog.persistenceWarning).font(.caption).foregroundStyle(.secondary).accessibilityIdentifier("settings.warning")
                    Button("Retry saving settings") { catalog.retrySettingsSave() }.accessibilityIdentifier("settings.retry")
                }
                if let item = failedOpen {
                    Text("Couldn’t open \(item.title).").accessibilityIdentifier("core.error")
                    Button("Retry") { open(item) }.accessibilityIdentifier("core.retry")
                } else if !catalog.error.isEmpty {
                    Text(catalog.error).accessibilityIdentifier("core.error")
                    Button("Retry") {
                        reload()
                    }.accessibilityIdentifier("core.retry")
                }
                if catalog.loading { ProgressView(loadingLabel).accessibilityIdentifier("core.loading") }
                if !path.isEmpty {
                    breadcrumbs
                    if let item = catalog.detail, item.id == path.last?.id {
                        detail(item, width: width, compact: compact)
                    }
                } else if screen == "Home" {
                    home(compact: compact)
                } else if screen == "Library" {
                    heading(catalog.libraryTitle(library))
                    grid(catalog.items, compact: compact)
                    if catalog.items.isEmpty && !catalog.loading && catalog.error.isEmpty {
                        Text("No titles in this library.").foregroundStyle(.secondary).accessibilityIdentifier("catalog.empty")
                    }
                    loadMore(search: false, shown: (catalog.items.count, "title", "titles"))
                } else if screen == "Search" {
                    search(compact: compact)
                } else if screen == "Jellyfin profile" {
                    Button("Back", systemImage: "chevron.left") { restore(profileOrigin) }
                        .frame(minHeight: ScreenroomTheme.controlSize)
                    heading("Jellyfin profile")
                    JellyfinProfileView(profile: catalog.jellyfinProfile).frame(maxWidth: 720, alignment: .leading)
                }
             }
             .padding(compact ? 16 : ScreenroomTheme.inset)
             .scrollTargetLayout()
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .overlay(alignment: .top) {
            if let opening {
                ProgressView("Opening \(opening)…").padding()
                    .background(ScreenroomTheme.surface, in: RoundedRectangle(cornerRadius: 12))
                    .allowsHitTesting(false)
            }
        }
        .scrollPosition(id: Binding(get: { catalog.navigationMemory.anchor(for: viewKey) }, set: { catalog.navigationMemory.remember(viewKey, anchor: $0) }))
        .onChange(of: catalog.loading) { _, loading in
            if !loading, let focus = catalog.navigationMemory.focus(for: viewKey) { navigationFocus = focus }
        }
        .onChange(of: catalog.navigationRestorationRevision) { _, revision in
            let key = viewKey
            Task { @MainActor in
                await Task.yield()
                guard revision == catalog.navigationRestorationRevision, key == viewKey else { return }
                if let anchor = catalog.navigationMemory.anchor(for: key) {
                    restorationReader.scrollTo(anchor, anchor: .top)
                }
                navigationFocus = catalog.navigationMemory.focus(for: key)
            }
        }
        .onChange(of: pageFocus) { _, id in
            guard let id else { return }
            restorationReader.scrollTo(id, anchor: .center)
            Task { @MainActor in
                await Task.yield()
                if pageFocus == id {
                    navigationFocus = "card.\(id)"
                    pageFocus = nil
                }
            }
        }
        #if os(tvOS)
        .focusSection()
        #endif
        }
    }

    private func home(compact: Bool) -> some View {
        let rows = catalog.rows.filter { !$0.items.isEmpty || $0.readError != nil }
        return VStack(alignment: .leading, spacing: 26) {
            HStack {
                heading("Home")
                Spacer()
                Button("Browse libraries", systemImage: "square.grid.2x2") {
                    library = "all"
                    go("Library")
                }.frame(minHeight: ScreenroomTheme.controlSize)
            }
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                let resume = row.id == "continue-watching"
                let rowID = "home.row.\(row.id)"
                VStack(alignment: .leading, spacing: 10) {
                    Text(row.title).font(.title2.weight(.semibold))
                        .accessibilityAddTraits(.isHeader).accessibilityIdentifier("home.row.\(index)")
                    if let failure = row.readError {
                        Text(homeRowError(failure.code)).foregroundStyle(ScreenroomTheme.muted)
                        Button("Retry") { Task { await catalog.retryHomeRows() } }
                            .accessibilityLabel("Retry \(row.title)")
                    }
                    if !row.items.isEmpty {
                        ScrollViewReader { reader in
                            ScrollView(.horizontal) {
                                LazyHStack(alignment: .top, spacing: 16) {
                                    ForEach(row.items.map(CatalogItem.init)) { item in
                                        card(item, width: resume ? (compact ? 252 : ScreenroomTheme.wideWidth) : (compact ? 136 : ScreenroomTheme.posterWidth), row: rowID, resume: resume)
                                    }
                                }.padding(8)
                            }
                            .onAppear {
                                if let focus = catalog.navigationMemory.focus(for: viewKey), focus.hasPrefix(rowID + ".card.") {
                                    reader.scrollTo(focus, anchor: .center)
                                }
                            }
                        }
                    }
                }.id(rowID)
                #if os(tvOS) || os(macOS)
                .focusSection()
                #endif
            }
            if rows.isEmpty && !catalog.loading && catalog.error.isEmpty {
                Text("Nothing to show on Home yet. Browse libraries or refresh to check again.").foregroundStyle(ScreenroomTheme.muted)
                refreshButton
            }
        }
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.largeTitle.weight(.semibold)).accessibilityAddTraits(.isHeader).accessibilityIdentifier("page.title")
    }

    private var loadingLabel: String {
        if !path.isEmpty { return "Loading title details…" }
        return switch screen {
        case "Home": "Loading Home…"
        case "Library": "Loading library…"
        case "Search": "Loading Search…"
        default: "Loading libraries…"
        }
    }

    private var breadcrumbs: some View {
        ScrollView(.horizontal) {
            HStack {
                Button { backToParent() } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "chevron.left").font(.system(size: 18, weight: .medium)).symbolRenderingMode(.monochrome)
                        Text("Back")
                    }.padding(.horizontal, 8).frame(minHeight: ScreenroomTheme.controlSize)
                }
                .buttonStyle(CompactNavigationStyle(focused: navigationFocus == "navigation.back"))
                .focused($navigationFocus, equals: "navigation.back")
                #if os(tvOS)
                .onMoveCommand { direction in
                    if direction == .left { sidebarToggleFocused = true }
                }
                #endif
                .accessibilityIdentifier("navigation.back")
                Button(screen == "Library" ? catalog.libraryTitle(library) : screen) { setPath([]) }
                    .buttonStyle(CompactNavigationStyle(focused: navigationFocus == "breadcrumb.root"))
                    .focused($navigationFocus, equals: "breadcrumb.root")
                    .accessibilityIdentifier("breadcrumb.root")
                ForEach(Array(path.enumerated()), id: \.element.id) { index, item in
                    Image(systemName: "chevron.right").foregroundStyle(.secondary).accessibilityHidden(true)
                    Button(item.title) {
                        if index == path.count - 1 { navigationFocus = firstDetailControl }
                        else { setPath(Array(path.prefix(index + 1))) }
                    }
                        .buttonStyle(CompactNavigationStyle(focused: navigationFocus == item.id))
                        .focused($navigationFocus, equals: item.id)
                        .accessibilityIdentifier("breadcrumb.\(item.id)")
                }
            }.frame(minHeight: ScreenroomTheme.controlSize).padding(.vertical, 8)
            #if !os(tvOS)
            .padding(.horizontal, 8)
            #endif
        }
    }

    private func cardFocus(_ item: CatalogItem, row: String?) -> String {
        (row.map { $0 + "." } ?? "") + "card.\(item.id)"
    }

    private func card(_ item: CatalogItem, width: CGFloat? = nil, seasonContext: Bool = false, row: String? = nil, resume: Bool = false) -> some View {
        let labels = item.labels(seasonContext: seasonContext)
        let focus = cardFocus(item, row: row)
        return Button { open(item, row: row) } label: {
            Group {
                if resume {
                    ResumeCard(item: item, width: width ?? ScreenroomTheme.wideWidth)
                } else {
                    VStack(alignment: .leading, spacing: 8) {
                        PosterView(item: item, seasonContext: seasonContext)
                            .aspectRatio(seasonContext ? 16.0 / 9 : 2.0 / 3, contentMode: .fit)
                        if seasonContext {
                            HStack(alignment: .firstTextBaseline) {
                                if !labels.number.isEmpty {
                                    Text(labels.number).font(.callout.weight(.semibold)).foregroundStyle(ScreenroomTheme.accent)
                                }
                                Text(item.title).font(.body.weight(.medium)).lineLimit(2)
                            }
                        } else {
                            if !labels.primary.isEmpty { Text(labels.primary).font(.body.weight(.medium)).lineLimit(2) }
                            let description = [labels.number, labels.subtitle].filter { !$0.isEmpty }.joined(separator: " · ")
                            if !description.isEmpty {
                                Text(description).font(.callout).foregroundStyle(ScreenroomTheme.muted).lineLimit(2)
                            }
                        }
                    }.frame(width: width, alignment: .leading)
                }
            }.contentShape(Rectangle())
        }
        .buttonStyle(PosterButtonStyle(focused: navigationFocus == focus))
        .focused($navigationFocus, equals: focus)
        .id(row == nil ? item.id : focus)
        .accessibilityLabel([labels.heading, labels.subtitle, item.playbackAccessibility].filter { !$0.isEmpty }.joined(separator: ", "))
        .accessibilityIdentifier("card.\(item.id)")
    }

    private func grid(_ items: [CatalogItem], compact: Bool, parent: CatalogItem? = nil) -> some View {
        let minimum = parent?.kind == "Season" ? (compact ? 232 : ScreenroomTheme.wideWidth * 0.84) : (compact ? 130 : ScreenroomTheme.posterWidth)
        return LazyVGrid(columns: [GridItem(.adaptive(minimum: minimum), spacing: 18, alignment: .top)], alignment: .leading, spacing: 26) {
            ForEach(items) { item in card(item, seasonContext: item.isSeasonChild(of: parent)) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .scrollTargetLayout()
        #if os(tvOS)
        .focusSection()
        #endif
    }

    private func detail(_ item: CatalogItem, width: CGFloat, compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: 28) {
            if width >= 640 {
                HStack(alignment: .top, spacing: 30) {
                    PosterView(item: item).frame(width: ScreenroomTheme.detailPosterWidth, height: ScreenroomTheme.detailPosterWidth * 1.5)
                    detailSummary(item).frame(maxWidth: .infinity, alignment: .leading)
                }
                #if os(tvOS)
                .focusSection()
                #endif
            } else {
                HStack(alignment: .center, spacing: 18) {
                    PosterView(item: item).frame(width: 114, height: 171)
                    titleInfo(item)
                }
                titleActions(item)
            }
            if catalog.detail?.id == item.id {
                if item.kind == "Series" || item.kind == "Season" {
                    Text(item.kind == "Series" ? "Seasons" : "Episodes").font(.title3.weight(.semibold))
                        .accessibilityAddTraits(.isHeader)
                    grid(catalog.children, compact: compact, parent: item)
                    if catalog.children.isEmpty && !catalog.loading && catalog.error.isEmpty {
                        Text(item.kind == "Series" ? "No seasons are available." : "No episodes are available.")
                            .foregroundStyle(.secondary).accessibilityIdentifier("catalog.empty")
                    }
                    loadMore(search: false, shown: item.kind == "Series"
                        ? (catalog.children.count, "season", "seasons")
                        : (catalog.children.count, "episode", "episodes"))
                }
                if !catalog.credits.isEmpty {
                    PeopleView(title: "Cast", people: catalog.credits.filter { $0.department.lowercased() == "cast" })
                    PeopleView(title: "Crew", people: catalog.credits.filter { $0.department.lowercased() != "cast" })
                }
            }
        }.frame(maxWidth: ScreenroomTheme.detailMaxWidth, alignment: .leading).id(item.id)
    }

    private func detailSummary(_ item: CatalogItem) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            titleInfo(item)
            titleActions(item)
        }
    }

    private func titleInfo(_ item: CatalogItem) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            heading(item.title)
            Text(item.year > 0 ? "\(item.kind) · \(item.year)" : item.kind)
                .foregroundStyle(ScreenroomTheme.muted).accessibilityIdentifier("detail.kind")
            let metadata = [item.value.subtitle, item.duration].filter { !$0.isEmpty }.joined(separator: " · ")
            if !metadata.isEmpty { Text(metadata).foregroundStyle(ScreenroomTheme.muted) }
            if item.kind == "Episode", let date = item.record?.date, !date.isEmpty {
                Text("Aired \(date)").font(.callout).foregroundStyle(ScreenroomTheme.muted)
            }
        }
    }

    private func play(_ item: CatalogItem, policy: PlaybackStartPolicy) {
        guard let client = catalog.client else { return }
        catalog.navigationMemory.remember(viewKey, focus: "detail.play")
        playbackTitle = item.title
        playback = NativePlayback(client: client, itemID: item.id, scope: catalog.scope, startPolicy: policy)
    }

    @ViewBuilder private func titleActions(_ item: CatalogItem) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            if item.kind == "Movie" || item.kind == "Episode" {
                let resume = item.progress.map { $0 > 0 && $0 < 100 } ?? false
                HStack(spacing: 16) {
                    Button { play(item, policy: .resume) } label: {
                        Label(resume ? "Resume" : "Play", systemImage: "play.fill")
                            .font(.headline).padding(.horizontal, 18)
                            .frame(minHeight: ScreenroomTheme.controlSize + 4)
                            .foregroundStyle(ScreenroomTheme.content)
                            .background(ScreenroomTheme.cream, in: RoundedRectangle(cornerRadius: 10))
                    }
                    .buttonStyle(PosterButtonStyle(focused: navigationFocus == "detail.play"))
                    .accessibilityIdentifier("detail.play")
                    .focused($navigationFocus, equals: "detail.play")
                    if resume {
                        Button("Start over") { play(item, policy: .beginning) }
                            .buttonStyle(CompactNavigationStyle(focused: navigationFocus == "detail.restart"))
                            .focused($navigationFocus, equals: "detail.restart")
                    }
                }
                .disabled(catalog.client == nil)
                if resume, let progress = item.progress { Text("\(Int(progress))% complete").font(.callout) }
            }
            if !item.overview.isEmpty { Text(item.overview).lineSpacing(4).fixedSize(horizontal: false, vertical: true) }
            if item.kind == "Collection" {
                Text("The catalog doesn’t list the titles in this collection.").foregroundStyle(ScreenroomTheme.muted)
            }
            if let record = item.record { ProviderRow(record: record) }
        }
    }

    private func selection(_ title: String, selected: Bool, disabled: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: selected ? "checkmark.square.fill" : "square").frame(minHeight: ScreenroomTheme.controlSize, alignment: .leading)
        }.buttonStyle(.borderless).disabled(disabled).accessibilityValue(selected ? "Selected" : "Not selected")
    }

    private func loadMore(search: Bool, shown: (count: Int, singular: String, plural: String)? = nil) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if !(search ? catalog.searchPage.token : catalog.itemPage.token).isEmpty {
                if let shown, shown.count > 0 {
                    Text("\(shown.count) \(shown.count == 1 ? shown.singular : shown.plural) shown")
                        .font(.caption).foregroundStyle(.secondary).accessibilityIdentifier("catalog.loadedCount")
                }
                if !catalog.pageError.isEmpty {
                    Text(catalog.pageError).font(.caption).foregroundStyle(.secondary).accessibilityIdentifier("catalog.pageError")
                }
                Button(catalog.pageError.isEmpty ? "Load more" : "Retry") {
                    let key = viewKey
                    let count = currentItems.count
                    Task {
                        await catalog.loadMore(search: search)
                        if key == viewKey && currentItems.count > count {
                            pageFocus = currentItems[count].id
                        }
                    }
                }
                    .frame(minHeight: ScreenroomTheme.controlSize)
                    .disabled(catalog.pageLoading)
                    .accessibilityLabel(catalog.pageError.isEmpty ? "Load more" : "Retry loading more")
                    .accessibilityIdentifier("catalog.loadMore")
            }
            if catalog.pageLoading { ProgressView("Loading more…") }
        }
    }

    private var currentItems: [CatalogItem] {
        if !path.isEmpty { return catalog.children }
        return screen == "Search" ? catalog.results : catalog.items
    }

    private func search(compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            Button("Back to \(searchOrigin.screen == "Library" ? catalog.libraryTitle(searchOrigin.library) : searchOrigin.screen)", systemImage: "chevron.left") { restore(searchOrigin) }
                .frame(minHeight: ScreenroomTheme.controlSize).accessibilityIdentifier("search.back")
            heading("Search")
            TextField("Search \(catalog.libraryTitle(library))", text: $query).accessibilityIdentifier("search.query")
                .focused($navigationFocus, equals: "search.query")
                .submitLabel(.search)
                .onSubmit {
                    if settled == viewKey, let first = catalog.results.first {
                        pageFocus = first.id
                    } else {
                        navigationFocus = "search.options"
                    }
                }
                .padding(14).background(ScreenroomTheme.surface, in: RoundedRectangle(cornerRadius: 10))
                .onAppear {
                    if query.isEmpty && catalog.navigationMemory.focus(for: viewKey) == nil {
                        navigationFocus = "search.query"
                    }
                }
                .onChange(of: query) { _, value in
                    if let limit = catalog.capabilities?.maximumQueryLength, value.count > limit { query = String(value.prefix(Int(limit))) }
                    if value.isEmpty { settled = nil }
                }
            HStack(spacing: 18) {
                Button(settings ? "Hide filters" : "Filters", systemImage: "line.3.horizontal.decrease.circle") { settings.toggle() }
                    .frame(minHeight: ScreenroomTheme.controlSize)
                    .focused($navigationFocus, equals: "search.options")
                    .accessibilityLabel(settings ? "Hide search settings" : "Show search settings")
                    .accessibilityIdentifier("search.options")
                if !query.isEmpty {
                    Button("Clear search") { query = ""; settled = nil; navigationFocus = "search.query" }
                        .frame(minHeight: ScreenroomTheme.controlSize)
                        .accessibilityIdentifier("search.clear")
                }
            }
            if settings { searchSettings }
            searchResults(compact: compact)
        }
    }

    private var searchSettings: some View {
        VStack(alignment: .leading, spacing: 12) {
            Divider()
            Picker("Library", selection: $library) {
                Text("All libraries").tag("all")
                ForEach(catalog.libraries.filter { $0.id != "all" }, id: \.id) { value in
                    Text(value.title).tag(value.id)
                }
            }
            Text("Catalog").font(.headline).accessibilityAddTraits(.isHeader)
            HStack {
                ForEach(catalog.capabilities?.sources ?? [], id: \.self) { source in
                    selection(choiceLabel(source), selected: options.source == source) { options.source = source; saveSettings() }
                        .accessibilityIdentifier("search.source.\(choiceLabel(source))")
                }
            }
            Text("Some results may be unavailable to play.")
                .font(.caption).foregroundStyle(.secondary)
            Text("Media types").font(.headline).accessibilityAddTraits(.isHeader)
            ViewThatFits(in: .horizontal) {
                HStack { typeChoices }
                VStack(alignment: .leading) { typeChoices }
            }
            Text("Search methods").font(.headline).accessibilityAddTraits(.isHeader)
            if let methods = catalog.capabilities?.methods, methods.contains("text") && methods.contains("fuzzy") {
                Text("Keep Keyword match or Similar spellings selected.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if catalog.capabilities?.methods.contains("title_only") == true {
                selection("Title only", selected: options.titleOnly) {
                    options.titleOnly.toggle()
                    if options.titleOnly {
                        options.methods.remove("semantic")
                        if options.methods.isEmpty, let method = catalog.capabilities?.methods.first(where: { $0 != "semantic" && $0 != "title_only" }) {
                            options.methods.insert(method)
                        }
                    }
                    saveSettings()
                }
            }
            ForEach(catalog.capabilities?.methods.filter { $0 != "title_only" } ?? [], id: \.self) { method in
                selection(searchMethodLabel(method), selected: options.methods.contains(method), disabled: (method == "semantic" && options.titleOnly) || (options.methods.contains(method) && (options.methods.count == 1 || (["text", "fuzzy"].contains(method) && options.methods.intersection(["text", "fuzzy"]).count == 1)))) {
                    if options.methods.contains(method) { options.methods.remove(method) } else { options.methods.insert(method) }
                    saveSettings()
                }.accessibilityIdentifier("search.method.\(choiceLabel(method))")
            }
            Divider()
        }
    }

    @ViewBuilder
    private func searchResults(compact: Bool) -> some View {
        let scope = catalog.libraryTitle(library)
        if query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            searchStatus("Enter a title to search \(scope).")
        } else if catalog.error.isEmpty || failedOpen != nil {
            if settled != viewKey || catalog.loading {
                if !catalog.loading {
                    ProgressView("Searching titles…").accessibilityIdentifier("search.status")
                }
            } else {
                if !catalog.searchDegradation.isEmpty {
                    Text("Search by meaning is unavailable. Other search methods still work.")
                        .font(.caption).foregroundStyle(.secondary).accessibilityIdentifier("search.degradation")
                }
                if catalog.results.isEmpty {
                    searchStatus("No matches in \(scope). Try a different search.")
                } else {
                    searchStatus("Results in \(scope) · \(catalog.results.count) loaded")
                    grid(catalog.results, compact: compact)
                }
                loadMore(search: true)
            }
        }
    }

    private func searchStatus(_ text: String) -> some View {
        Text(text).foregroundStyle(.secondary).accessibilityIdentifier("search.status")
    }

    private var typeChoices: some View {
        ForEach(catalog.capabilities?.types.map(searchType) ?? [], id: \.self) { kind in
            selection(choiceLabel(kind), selected: options.types.contains(kind), disabled: options.types.contains(kind) && options.types.count == 1) {
                  if options.types.contains(kind) { options.types.remove(kind) } else { options.types.insert(kind) }
                  saveSettings()
            }.accessibilityIdentifier("search.type.\(kind)")
        }
    }
}

private struct PosterButtonStyle: ButtonStyle {
    let focused: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .multilineTextAlignment(.leading)
            .opacity(configuration.isPressed ? 0.76 : 1)
            .overlay {
                if focused {
                    RoundedRectangle(cornerRadius: 14)
                        .stroke(ScreenroomTheme.cream, lineWidth: 3).padding(-5)
                        .allowsHitTesting(false)
                }
            }
    }
}

private struct ResumeCard: View {
    let item: CatalogItem
    let width: CGFloat
    private var posterWidth: CGFloat { width * 0.35 }
    var body: some View {
        let labels = item.labels()
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 6) {
                Text(labels.primary.isEmpty ? item.title : labels.primary).font(.headline).lineLimit(2)
                let sub = [labels.number, labels.subtitle].filter { !$0.isEmpty }.joined(separator: " · ")
                if !sub.isEmpty { Text(sub).font(.callout).lineLimit(2) }
                Spacer(minLength: 8)
                if let progress = item.progress {
                    Text("\(Int(progress))% complete").font(.caption)
                    ProgressView(value: progress, total: 100).tint(ScreenroomTheme.accent)
                        .accessibilityHidden(true)
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let art = item.artwork {
                CoreImage(url: art.url).scaledToFill()
                    .frame(width: posterWidth, height: posterWidth * 1.5).clipped()
            }
        }
        .frame(width: width)
        .frame(minHeight: posterWidth * 1.5)
        .background(CoverBackground(id: item.id))
        .overlay(alignment: .topTrailing) { if item.watched { WatchedBadge() } }
        .clipShape(RoundedRectangle(cornerRadius: 12))
    }
}

private struct CoverBackground: View {
    let id: String
    var body: some View {
        let tint = ScreenroomTheme.tint(for: id)
        LinearGradient(colors: [tint.opacity(0.52), tint.opacity(0.09)], startPoint: .topLeading, endPoint: .bottomTrailing)
            .background(ScreenroomTheme.sidebar)
    }
}

private struct WatchedBadge: View {
    var body: some View {
        Image(systemName: "checkmark")
            .font(.caption.weight(.bold)).foregroundStyle(.white).padding(8)
            .background(.black.opacity(0.84), in: Circle())
            .padding(8).accessibilityHidden(true)
    }
}

struct PosterView: View {
    @Environment(CatalogStore.self) private var catalog
    let item: CatalogItem
    var seasonContext = false
    @State private var loaded = false
    private var artworkStatus: String {
        guard let url = item.artwork?.url else { return "artwork.missing" }
        if loaded { return "artwork.loaded" }
        return catalog.failedArtwork.contains(url) ? "artwork.error" : "artwork.loading"
    }

    var body: some View {
        GeometryReader { geometry in
            let width = geometry.size.width
            ZStack {
                CoverBackground(id: item.id)
                Text(item.labels(seasonContext: seasonContext).heading.isEmpty ? item.title : item.labels(seasonContext: seasonContext).heading)
                    .font(.headline).multilineTextAlignment(.center).lineLimit(5)
                    .foregroundStyle(ScreenroomTheme.cream).padding(12)
                if let art = item.artwork {
                    CoreImage(url: art.url, onLoad: { loaded = $0 }).scaledToFill()
                        .frame(width: width, height: geometry.size.height).clipped()
                }
                if let progress = item.progress {
                    VStack { Spacer(); ZStack(alignment: .leading) {
                        Rectangle().fill(.black.opacity(0.75))
                        Rectangle().fill(ScreenroomTheme.accent).frame(width: max(0, width - 20) * min(100, max(0, progress)) / 100)
                    }.frame(height: 5).padding(10) }
                }
            }
            .frame(width: width, height: geometry.size.height)
            .overlay(alignment: .topTrailing) {
                if item.watched { WatchedBadge() }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
            .accessibilityElement(children: .ignore)
            .accessibilityIdentifier(artworkStatus)
            .accessibilityLabel([item.labels(seasonContext: seasonContext).heading, item.kind == "Episode" ? item.title : "", item.artwork == nil ? "No poster" : "Poster", item.playbackAccessibility].filter { !$0.isEmpty }.joined(separator: ", "))
            .accessibilityValue(item.artwork.map { catalog.failedArtwork.contains($0.url) ? "Artwork unavailable" : "" } ?? "")
    }
}

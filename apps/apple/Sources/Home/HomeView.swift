import SwiftUI

struct HomeView: View {
    @Environment(AppleSession.self) private var session
    @Environment(\.scenePhase) private var phase
    @State private var remoteItem: CatalogItem?
    @State private var remoteNotice = ""
    private struct Origin {
        var screen = "Home"
        var library = "all"
        var path: [CatalogItem] = []
        var depths: [Int] = []
    }
    private struct PersonOrigin {
        let location: Origin
        let episode: String?
        let episodeHint: CatalogItem?
        let query: String
        let mode: SearchMode
        let person: Credit?
        let options: SearchOptions
        let settings: Bool
    }

    @State private var catalog: CatalogStore
    @State private var refresh = 0
    @State private var completedRefresh = 0
    @State private var navigationTask: Task<Void, Never>?
    @State private var failedOpen: CatalogItem?
    @State private var openingTimedOut = false
    @State private var navigationGeneration = 0
    @State private var expanded = false
    @State private var screen = "Home"
    @State private var library = "all"
    @State private var path: [CatalogItem] = []
    @State private var previousDepths: [Int] = []
    @State private var query = ""
    @State private var mode = SearchMode.all
    @State private var person: Credit?
    @State private var personHistory: [PersonOrigin] = []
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
    @State private var playing: CatalogItem?
    @State private var selectedEpisode: String?
    @State private var episodeHint: CatalogItem?
    @State private var episodeAnchor: String?
    @State private var episodePosition: String?
    @State private var creditAttempt = 0
    @State private var creditResult: (request: CatalogStore.EpisodeCreditRequest, people: [Credit], error: String)?
    @State private var watchTask: Task<Void, Never>?
    @State private var submittingWatch = false
    @State private var watchConfirmation: WatchChange?
    @State private var watchMessage = ""
    @State private var watchFailed = false
    @State private var watchRevision = 0
    @State private var showingSynopsis = false
    @State private var watchTarget: String?
    @State private var watchGeneration = 0
    @FocusState private var navigationFocus: String?
    @State private var searchEntry = 0
    @State private var submittedSearch: CatalogNavigationKey?

    init(store: CatalogStore) {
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
                if screen == "Settings" {
                    JellyfinProfileView(profile: catalog.jellyfinProfile, width: geometry.size.width, back: {
                        restore(profileOrigin)
                    }) {
                        Text("Media types for new searches").font(ScreenroomTheme.section)
                        if catalog.capabilities != nil {
                            typeChoices
                        } else if catalog.loading {
                            CatalogSkeleton(shape: .settings, rows: 3)
                        } else {
                            Text(catalog.error.isEmpty ? "Search options unavailable." : catalog.error)
                            Button("Retry", action: reload)
                        }
                    }
                } else if compact {
                    VStack(spacing: 0) {
                        content(compact: true, width: geometry.size.width - 32)
                        if expanded {
                            ScrollView {
                                VStack(alignment: .leading, spacing: 6) {
                                    browseButtons
                                    libraryButtons
                                    Divider()
                                    refreshButton
                                }.padding(.horizontal, 16)
                            }
                            .frame(maxHeight: min(geometry.size.height * 0.45, 380))
                            .background(ScreenroomTheme.content)
                        }
                        bottomBar
                    }
                } else {
                    HStack(alignment: .top, spacing: 0) {
                        sidebar
                        content(compact: false, width: geometry.size.width - ScreenroomTheme.railWidth(expanded) - ScreenroomTheme.inset * 2)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(ScreenroomTheme.content.ignoresSafeArea())
            .disabled(playback != nil)
            .accessibilityHidden(playback != nil)
            .overlay {
                if let playback, let playing {
                    EpisodePlayer(playback: playback, item: playing, catalog: catalog,
                                  autoplay: session.account?.effective?.autoplay != "off", exit: {
                        guard self.playback === playback else { return }
                        self.playback = nil
                        self.playing = nil
                        episodeHint = nil
                        returnFromPlayer = true
                        catalog.invalidate()
                        refresh += 1
                    }, advance: { next, seasonPath in
                        guard self.playback === playback else { return }
                        if let seasonPath { setPath(seasonPath) }
                        selectedEpisode = next.id
                        episodeHint = next
                        play(next, policy: .beginning)
                    })
                    .id(ObjectIdentifier(playback))
                }
            }
        }
        .preferredColorScheme(.dark)
        .buttonStyle(DotButtonStyle())
        .font(ScreenroomTheme.body)
        .foregroundStyle(ScreenroomTheme.text)
        .tint(ScreenroomTheme.cream)
        .environment(catalog)
        .sheet(item: $remoteItem) { item in
            ScrollView {
                VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
                    Button("Done") { remoteItem = nil }
                    Text("Play \(item.title) on…").font(ScreenroomTheme.section)
                    if !session.message.isEmpty { Text(session.message) }
                    DevicePane(item: item)
                }.padding(ScreenroomTheme.inset)
            }.buttonStyle(DotButtonStyle()).preferredColorScheme(.dark)
        }
        .alert("Remote playback", isPresented: Binding(get: { !remoteNotice.isEmpty }, set: { if !$0 { remoteNotice = "" } })) {
            Button("OK") { remoteNotice = "" }
        } message: { Text(remoteNotice) }
        .task(id: phase) {
            guard phase == .active, session.account != nil else { return }
            while !Task.isCancelled, session.catalog === catalog {
                if let command = await session.pulse(presence(), from: catalog) {
                    await receive(command)
                }
                do { try await Task.sleep(for: .seconds(5)) } catch { return }
            }
        }
        .task(id: episodeCreditRequest) {
            guard let request = episodeCreditRequest else { creditResult = nil; return }
            do {
                let people = try await catalog.episodeCredits(request)
                guard !Task.isCancelled, request == episodeCreditRequest else { return }
                creditResult = (request, people, "")
            } catch {
                guard !Task.isCancelled, request == episodeCreditRequest else { return }
                let message = OperationTimeout.matches(error) ? "Loading episode credits timed out." : "Couldn’t load episode credits."
                creditResult = (request, [], message)
            }
        }
        .task(id: "\(viewKey)|\(refresh)|\(watchRevision)|\(catalog.jellyfinProfile.revision)") {
            let requested = viewKey
            let requestedRefresh = refresh
            let refreshing = requestedRefresh > completedRefresh
            let previousCount = requested.itemID == catalog.detail?.id ? catalog.children.count : 0
            if refreshing { status = "" }
            if requested.screen == "Search" && requested.itemID.isEmpty { settled = nil }
            let accepted = await catalog.visit(requested, options: options, forceBootstrap: refreshing)
            if accepted && requested == viewKey {
                if let season = path.last, season.kind == "Season" {
                    let selectedEpisode = self.selectedEpisode
                    await catalog.revealEpisode(selectedEpisode, season: season.id, minimumCount: previousCount)
                    guard !Task.isCancelled, requested == viewKey else { return }
                    if playback == nil && previousCount == 0 && selectedEpisode == self.selectedEpisode { episodeAnchor = selectedEpisode }
                }
                if screen == "Search" && path.isEmpty {
                    settled = requested
                    if submittedSearch == requested { focusSearchResult() }
                }
                if playback != nil {
                    navigationFocus = nil
                } else if returnFromPlayer {
                    returnFromPlayer = false
                    navigationFocus = "detail.play"
                } else if !path.isEmpty && catalog.navigationMemory.focus(for: requested) == nil {
                    navigationFocus = firstDetailControl
                }
            }
            if refreshing && !Task.isCancelled {
                completedRefresh = requestedRefresh
                if path.isEmpty && catalog.error.isEmpty && catalog.people.error.isEmpty { status = "Catalog refreshed." }
            }
        }
        .onChange(of: catalog.capabilities) { _, capabilities in
            if let capabilities { options.reconcile(capabilities, preferences: catalog.preferences) }
        }
        .onChange(of: library) { _, _ in saveSettings() }
        .onChange(of: navigationFocus) { previous, focus in
            if let focus, focus != "search.query" {
                submittedSearch = nil
                #if os(tvOS)
                if previous == "search.query", focus == "search.options" || focus.hasPrefix("search.mode.") {
                    navigationFocus = "search.mode.\(mode.rawValue)"
                }
                #endif
            }
        }
        .onChange(of: viewKey) { _, key in
            cancelWatch()
            if submittedSearch != key { submittedSearch = nil }
            if opening != nil || failedOpen != nil { setPath(path) }
        }
        .onChange(of: catalog.scope.sourceId) { _, _ in
            selectedEpisode = nil
            episodeHint = nil
            episodePosition = nil
            episodeAnchor = nil
            endPlayback()
            person = nil
            personHistory = []
        }
        .onChange(of: catalog.jellyfinProfile.revision) { _, _ in
            cancelWatch()
            selectedEpisode = nil
            episodeHint = nil
            episodePosition = nil
            episodeAnchor = nil
            person = nil
            personHistory = []
            navigationGeneration += 1
            navigationTask?.cancel()
            opening = nil
            failedOpen = nil
            searchOrigin.path = []
            searchOrigin.depths = []
            profileOrigin.path = []
            profileOrigin.depths = []
            endPlayback()
        }
        .onDisappear {
            cancelWatch()
            navigationGeneration += 1
            navigationTask?.cancel()
            if let playback { Task { await playback.close(reason: "unmount") } }
        }
        #if os(tvOS) || os(macOS)
        .onExitCommand {
            guard playback == nil else { return }
            if opening != nil { setPath(path) }
            else if expanded { expanded = false }
            else if !path.isEmpty { backToParent() }
            else if settings && screen == "Search" { settings = false; navigationFocus = "search.options" }
            else if screen == "Search" { backFromSearch() }
            else if screen == "Settings" { restore(profileOrigin) }
            else if screen != "Home" { go("Home") }
        }
        #endif
    }

    private func setPath(_ value: [CatalogItem]) {
        if value.last?.id != path.last?.id {
            selectedEpisode = nil
            episodeHint = nil
            episodeAnchor = nil
            episodePosition = nil
        }
        opening = nil
        pageFocus = nil
        failedOpen = nil
        navigationGeneration += 1
        navigationTask?.cancel()
        path = value
        previousDepths.removeAll { $0 >= value.count }
    }

    private func backToParent() {
        if let selectedEpisode {
            cancelWatch()
            self.selectedEpisode = nil
            episodeHint = nil
            episodeAnchor = nil
            catalog.navigationMemory.remember(viewKey, focus: "card.\(selectedEpisode)")
            pageFocus = selectedEpisode
            return
        }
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
        if selectedEpisode != nil { return "detail.play" }
        if title.kind == "Movie" || title.kind == "Episode" { return "detail.play" }
        if let first = catalog.children.first { return "card.\(first.id)" }
        return "navigation.back"
    }

    private func reload() {
        cancelWatch()
        setPath(path)
        catalog.invalidate()
        refresh += 1
    }

    private func go(_ destination: String) {
        if destination == "Settings" && screen != destination { profileOrigin = origin }
        if destination == "Home" || CatalogItem.browseKinds[destination] != nil { library = "all" }
        expanded = false
        screen = destination
        setPath([])
        status = ""
    }

    private func open(_ item: CatalogItem, row: String? = nil) {
        if item.isSeasonChild(of: path.last) {
            if selectedEpisode == item.id { return }
            cancelWatch()
            pageFocus = nil
            selectedEpisode = item.id
            episodeHint = item
            episodeAnchor = nil
            catalog.navigationMemory.remember(viewKey, focus: "card.\(item.id)")
            return
        }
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
                if let episode = ancestors.last, episode.isSeasonChild(of: ancestors.dropLast().last) {
                    setPath(Array(ancestors.dropLast()))
                    selectedEpisode = episode.id
                    var direct = episode.value
                    if direct.progressPercent == nil { direct.progressPercent = item.value.progressPercent }
                    episodeHint = CatalogItem(value: direct)
                    catalog.navigationMemory.remember(viewKey, focus: "detail.play")
                } else { setPath(ancestors) }
            } catch {
                if !Task.isCancelled && current == navigationGeneration && originKey == viewKey &&
                    profile == catalog.jellyfinProfile.revision {
                    opening = nil
                    openingTimedOut = OperationTimeout.matches(error)
                    failedOpen = item
                }
            }
        }
    }

    private func startSearch() {
        if screen != "Search" {
            searchOrigin = origin
        }
        personHistory = []
        person = nil
        mode = .all
        query = ""
        settled = nil
        settings = false
        options.source = "all"
        options.titleOnly = false
        options.methods = Set(catalog.capabilities?.methods.filter { $0 != "title_only" } ?? ["text", "fuzzy", "semantic"])
        saveSettings()
        go("Search")
        searchEntry += 1
    }

    private func pickPerson(_ credit: Credit, row: String, focus: String) {
        catalog.navigationMemory.remember(viewKey, anchor: row, focus: focus)
        if screen != "Search" {
            searchOrigin = origin
            personHistory = []
        }
        personHistory.append(PersonOrigin(location: origin, episode: selectedEpisode, episodeHint: episodeHint,
            query: query, mode: mode,
            person: screen == "Search" ? person : nil, options: options, settings: settings))
        if personHistory.count > 16 { personHistory.removeFirst() }
        person = credit
        mode = .titles
        query = ""
        settings = false
        settled = nil
        go("Search")
    }

    private func backFromSearch() {
        guard let previous = personHistory.popLast() else { restore(searchOrigin); return }
        person = previous.person
        mode = previous.mode
        query = previous.query
        options = previous.options
        settings = previous.settings
        restore(previous.location)
        selectedEpisode = previous.episode
        episodeHint = previous.episodeHint
    }

    private func menuButton(_ title: String, _ icon: String, libraryID: String? = nil, testName: String? = nil, bottom: Bool = false, action: @escaping () -> Void) -> some View {
        let selected = libraryID.map { screen == "Library" && library == $0 } ?? (screen == title || (title == "Libraries" && screen == "Library"))
        let identifier = "menu.\(testName ?? title)"
        let horizontal = expanded && !bottom
        return Button(action: action) {
            Group {
                if horizontal {
                    HStack(spacing: 12) {
                        Image(systemName: icon).frame(width: 24 * ScreenroomTheme.scale)
                        Text(title).multilineTextAlignment(.leading).lineLimit(2)
                        Spacer(minLength: 0)
                        if selected { SelectionDot() }
                    }.padding(.horizontal, 12)
                } else {
                    VStack(spacing: 4) {
                        Image(systemName: icon).font(.system(size: 20 * ScreenroomTheme.scale, weight: .medium))
                        Text(title).font(.system(size: (bottom ? 12 : 14) * ScreenroomTheme.scale))
                            .lineLimit(1).minimumScaleFactor(0.85)
                    }
                    .padding(.vertical, 9 * ScreenroomTheme.scale)
                    .frame(maxWidth: .infinity)
                    .overlay(alignment: .topTrailing) {
                        if selected { SelectionDot().padding(.trailing, 8).padding(.top, 10) }
                    }
                }
            }
            .frame(maxWidth: .infinity, minHeight: ScreenroomTheme.controlSize)
            .contentShape(Rectangle())
        }
        .buttonStyle(DotButtonStyle(kind: .navigation, selected: selected))
        .focused($navigationFocus, equals: identifier)
        .accessibilityLabel(title)
        .accessibilityValue(selected ? "Selected" : "Not selected")
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(identifier)
        #if os(macOS)
        .help(title)
        #endif
    }

    private var browseButtons: some View {
        Group {
            menuButton("Movies", "film.fill") { go("Movies") }
            menuButton("Shows", "tv.fill") { go("Shows") }
            menuButton("Collections", "rectangle.stack.fill") { go("Collections") }
            menuButton("Libraries", "books.vertical.fill") { go("Libraries") }
        }
    }

    private var libraryButtons: some View {
        Group {
            menuButton("All libraries", "square.grid.2x2.fill", libraryID: "all") { library = "all"; go("Library") }
            ForEach(catalog.libraries.filter { $0.id != "all" }, id: \.id) { value in
                menuButton(value.title, "rectangle.stack", libraryID: value.id, testName: "library.\(value.id)") {
                    library = value.id
                    go("Library")
                }
            }
        }
    }

    private var refreshButton: some View {
        Button { reload() } label: {
            Label("Refresh", systemImage: "arrow.clockwise").frame(maxWidth: .infinity)
        }.accessibilityLabel("Refresh")
    }

    private var bottomBar: some View {
        HStack(spacing: 2) {
            menuButton("Home", "house", bottom: true) { go("Home") }
            menuButton("Search", "magnifyingglass", testName: "Search titles", bottom: true) { startSearch() }
            menuButton("Libraries", "books.vertical.fill", bottom: true) { expanded.toggle() }
            .accessibilityLabel(expanded ? "Collapse sidebar" : "Expand sidebar")
            .accessibilityHint("Movies, shows, collections, libraries and refresh")
            .accessibilityIdentifier("sidebar.toggle")
            menuButton("Settings", "gearshape.fill", bottom: true) { go("Settings") }
        }
        .padding(6).background(ScreenroomTheme.surface)
        .overlay(alignment: .top) { ScreenroomTheme.hairline.frame(height: 1) }
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 8) {
            sidebarToggle
            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    menuButton("Home", "house") { go("Home") }
                    menuButton("Search", "magnifyingglass", testName: "Search titles") { startSearch() }
                    browseButtons
                    if expanded && screen != "Libraries" { libraryButtons }
                    ScreenroomTheme.hairline.frame(height: 1).padding(10)
                }
            }
            if expanded {
                refreshButton
            }
            menuButton("Settings", "gearshape.fill") { go("Settings") }
        }
        .padding(.horizontal, 8 * ScreenroomTheme.scale)
        .padding(.vertical, 16 * ScreenroomTheme.scale)
        .frame(width: ScreenroomTheme.railWidth(expanded))
        .frame(maxHeight: .infinity, alignment: .topLeading)
        .background(ScreenroomTheme.surface.ignoresSafeArea())
        .overlay(alignment: .trailing) { ScreenroomTheme.hairline.frame(width: 1) }
        #if os(tvOS) || os(macOS)
        .focusSection()
        #endif
    }

    private var sidebarToggle: some View {
        Button { expanded.toggle() } label: {
            let layout = expanded ? AnyLayout(HStackLayout(spacing: 10)) : AnyLayout(VStackLayout(spacing: 3))
            layout {
                brand
                if expanded {
                    Text("Screenroom").font(ScreenroomTheme.section)
                    Spacer(minLength: 0)
                    Image(systemName: "sidebar.left")
                } else {
                    Text("Menu").font(.system(size: 14 * ScreenroomTheme.scale))
                }
            }
            .padding(8).frame(maxWidth: .infinity).contentShape(Rectangle())
        }
        .buttonStyle(DotButtonStyle(kind: .navigation, selected: true))
        .focused($navigationFocus, equals: "sidebar.toggle")
        .accessibilityLabel(expanded ? "Collapse sidebar" : "Expand sidebar")
        .accessibilityIdentifier("sidebar.toggle")
        #if os(macOS)
        .help(expanded ? "Collapse sidebar" : "Expand sidebar")
        #endif
    }

    private var brand: some View {
        DotGlyph(symbol: "play.fill", size: 32.5 * ScreenroomTheme.scale)
        .frame(width: 40 * ScreenroomTheme.scale, height: 40 * ScreenroomTheme.scale)
    }

    private var viewKey: CatalogNavigationKey {
        CatalogNavigationKey(screen: screen, library: library, itemID: path.last?.id ?? "",
            query: screen == "Search" ? query : "", source: options.source,
            types: options.types.sorted(), methods: options.methods.sorted(), titleOnly: options.titleOnly,
            sourceID: catalog.scope.sourceId, mode: screen == "Search" ? mode : .titles,
            personID: screen == "Search" ? person?.id ?? "" : "")
    }

    private func content(compact: Bool, width: CGFloat) -> some View {
        ScrollViewReader { restorationReader in
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                if !status.isEmpty { Text(status).foregroundStyle(ScreenroomTheme.status).accessibilityIdentifier("refresh.status") }
                if let item = failedOpen {
                    DotGlyph(symbol: "error", size: 36)
                    Text(openingTimedOut ? "Opening \(item.title) timed out." : "Couldn’t open \(item.title).")
                        .foregroundStyle(ScreenroomTheme.error).accessibilityIdentifier("core.error")
                    Button("Retry") { open(item) }.accessibilityIdentifier("core.retry")
                } else if !catalog.error.isEmpty {
                    DotGlyph(symbol: "error", size: 36)
                    Text(catalog.error).foregroundStyle(ScreenroomTheme.error).accessibilityIdentifier("core.error")
                    Button("Retry") {
                        reload()
                    }.accessibilityIdentifier("core.retry")
                }
                if catalog.loading && path.isEmpty && screen != "Search" {
                    LoadingLabel(loadingLabel).accessibilityIdentifier("core.loading")
                }
                if catalog.loading && path.isEmpty && screen != "Search" && catalog.rows.isEmpty && catalog.items.isEmpty {
                    if screen == "Libraries" {
                        if catalog.libraries.isEmpty { CatalogSkeleton(shape: .settings, rows: 4) }
                    } else {
                        CatalogSkeleton(compact: compact, rows: 2)
                    }
                }
                if !path.isEmpty {
                    breadcrumbs
                    if let item = catalog.detail, item.id == path.last?.id {
                        detail(item, width: width, compact: compact)
                    } else if let item = path.last, catalog.loading {
                        detail(item, width: width, compact: compact).disabled(true)
                    }
                } else if screen == "Home" {
                    home(compact: compact)
                } else if screen == "Libraries" {
                    libraryOverview
                } else if screen == "Library" || CatalogItem.browseKinds[screen] != nil {
                    browseTitles(compact: compact)
                } else if screen == "Search" {
                    search(compact: compact)
                }
             }
             .padding(compact ? 16 : ScreenroomTheme.inset)
             .scrollTargetLayout()
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .overlay(alignment: .top) {
            if let opening {
                LoadingLabel("Opening \(opening)…").padding()
                    .background(ScreenroomTheme.surface, in: RoundedRectangle(cornerRadius: ScreenroomTheme.radius))
                    .allowsHitTesting(false)
            } else if catalog.loading && !path.isEmpty {
                LoadingLabel(loadingLabel).padding()
                    .background(ScreenroomTheme.surface, in: RoundedRectangle(cornerRadius: ScreenroomTheme.radius))
                    .accessibilityIdentifier("core.loading").allowsHitTesting(false)
            }
        }
        .onChange(of: episodeAnchor) { _, id in
            guard let id, selectedEpisode == id, playback == nil else { return }
            episodePosition = id
            let returningToPerson = catalog.navigationMemory.focus(for: viewKey)?.hasPrefix("person.Episode ") == true
            if !returningToPerson { restorationReader.scrollTo("detail.play", anchor: .bottom) }
            Task { @MainActor in
                await Task.yield()
                guard episodeAnchor == id, selectedEpisode == id, playback == nil else { return }
                if !returningToPerson { navigationFocus = "detail.play" }
                episodeAnchor = nil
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
                if selectedEpisode == nil, let anchor = catalog.navigationMemory.anchor(for: key) {
                    restorationReader.scrollTo(anchor, anchor: .top)
                }
                if let focus = catalog.navigationMemory.focus(for: key), navigationFocus != "search.query" {
                    navigationFocus = focus
                }
            }
        }
        .onChange(of: pageFocus) { _, id in
            guard let id else { return }
            let initialFocus = navigationFocus
            if path.last?.kind == "Season" {
                episodePosition = id
            } else { restorationReader.scrollTo(id, anchor: .center) }
            Task { @MainActor in
                await Task.yield()
                if pageFocus == id {
                    if navigationFocus == initialFocus || navigationFocus == nil {
                        navigationFocus = "card.\(id)"
                    }
                    pageFocus = nil
                }
            }
        }
        #if os(tvOS)
        .focusSection()
        #endif
        }
    }

    private var libraryOverview: some View {
        let libraries = catalog.libraries.filter { $0.id != "all" }
        return VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            heading("Libraries")
            refreshButton.disabled(catalog.loading)
            if let account = session.account {
                ForEach(account.libraries, id: \.id) { library in
                    Text([library.name, library.status, library.lastSync].filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(ScreenroomTheme.caption)
                }
            }
            if libraries.isEmpty && !catalog.loading && catalog.error.isEmpty {
                Text("No libraries are available.").accessibilityIdentifier("catalog.empty")
            } else if !libraries.isEmpty {
                Text("\(libraries.count) available").foregroundStyle(ScreenroomTheme.muted)
                ForEach(libraries, id: \.id) { value in
                    Button { library = value.id; go("Library") } label: {
                        HStack {
                            Label(value.title, systemImage: "books.vertical.fill")
                            Spacer()
                            Image(systemName: "chevron.right")
                        }
                    }.accessibilityIdentifier("library.open.\(value.id)")
                }
                Button("All libraries") { library = "all"; go("Library") }
            }
        }
    }

    private func browseTitles(compact: Bool) -> some View {
        let titles = catalog.titles(for: screen)
        return VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            heading(screen == "Library" ? catalog.libraryTitle(library) : screen)
            grid(titles, compact: compact)
            if titles.isEmpty && !catalog.loading && !catalog.pageLoading && catalog.error.isEmpty && catalog.pageError.isEmpty {
                Text(!catalog.itemPage.token.isEmpty ? "No matches on the pages loaded so far." :
                    screen == "Library" ? "No titles in this library." : "No \(screen.lowercased()) in the catalog.")
                    .foregroundStyle(.secondary).accessibilityIdentifier("catalog.empty")
            }
            loadMore(search: false, shown: (titles.count, "title", "titles"))
        }
    }

    private func home(compact: Bool) -> some View {
        let rows = catalog.rows.filter { !$0.items.isEmpty || $0.readError != nil }
        return VStack(alignment: .leading, spacing: 26) {
            heading("Home").padding(.leading, 8)
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                let resume = row.id == "continue-watching"
                let rowID = "home.row.\(row.id)"
                VStack(alignment: .leading, spacing: 6) {
                    Text(row.title).font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.bright).padding(.leading, 8)
                        .accessibilityAddTraits(.isHeader).accessibilityIdentifier("home.row.\(index)")
                    if let failure = row.readError {
                        Text(homeRowError(failure.code)).foregroundStyle(ScreenroomTheme.error)
                        Button("Retry") { Task { await catalog.retryHomeRows() } }
                            .accessibilityLabel("Retry \(row.title)")
                    }
                    if !row.items.isEmpty {
                        ScrollViewReader { reader in
                            CatalogRail {
                                LazyHStack(alignment: .top, spacing: ScreenroomTheme.gap) {
                                    ForEach(row.items.map(CatalogItem.init)) { item in
                                        card(item, width: resume ? (compact ? 252 : ScreenroomTheme.wideWidth) : (compact ? 136 : ScreenroomTheme.posterWidth), row: rowID, resume: resume)
                                    }
                                }.padding(8)
                            }
                            .scrollIndicators(.hidden)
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
        Text(title).font(ScreenroomTheme.heading).tracking(-0.5).foregroundStyle(ScreenroomTheme.bright)
            .accessibilityAddTraits(.isHeader).accessibilityIdentifier("page.title")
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
        CatalogRail {
            HStack {
                Button { backToParent() } label: {
                    HStack(spacing: 8) {
                        DotGlyph(symbol: "chevron.left", size: 21 * ScreenroomTheme.scale)
                        Text("Back")
                    }.padding(.horizontal, 8).frame(minHeight: ScreenroomTheme.controlSize)
                }
                .buttonStyle(DotButtonStyle(kind: .link))
                .focused($navigationFocus, equals: "navigation.back")
                #if os(tvOS)
                .onMoveCommand { direction in
                    if direction == .left { navigationFocus = "sidebar.toggle" }
                }
                #endif
                .accessibilityIdentifier("navigation.back")
                Button(screen == "Library" ? catalog.libraryTitle(library) : screen) { setPath([]) }
                    .buttonStyle(DotButtonStyle(kind: .link))
                    .focused($navigationFocus, equals: "breadcrumb.root")
                    .accessibilityIdentifier("breadcrumb.root")
                ForEach(Array(path.enumerated()), id: \.element.id) { index, item in
                    Image(systemName: "chevron.right").foregroundStyle(.secondary).accessibilityHidden(true)
                    Button(item.title) {
                        if index == path.count - 1 && selectedEpisode != nil { backToParent() }
                        else if index == path.count - 1 { navigationFocus = firstDetailControl }
                        else { setPath(Array(path.prefix(index + 1))) }
                    }
                        .buttonStyle(DotButtonStyle(kind: .link))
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
        let focused = navigationFocus == focus
        return Button { open(item, row: row) } label: {
            Group {
                if resume {
                    ResumeCard(item: item, width: width ?? ScreenroomTheme.wideWidth)
                        .artworkFocus(focused)
                } else {
                    VStack(alignment: .leading, spacing: 5) {
                        PosterView(item: item, seasonContext: seasonContext)
                            .aspectRatio(seasonContext ? 16.0 / 9 : 2.0 / 3, contentMode: .fit)
                            .artworkFocus(focused)
                            .padding(.bottom, 4)
                        if seasonContext {
                            HStack(alignment: .firstTextBaseline) {
                                if !labels.number.isEmpty {
                                    Text(labels.number).font(ScreenroomTheme.caption.weight(.semibold)).foregroundStyle(ScreenroomTheme.muted)
                                }
                                Text(item.title).font(ScreenroomTheme.body.weight(.semibold)).lineLimit(2)
                            }
                        } else {
                            if !labels.primary.isEmpty { Text(labels.primary).font(ScreenroomTheme.body.weight(.semibold)).lineLimit(2) }
                            let description = item.kind == "Episode"
                                ? [labels.number, labels.subtitle].filter { !$0.isEmpty }.joined(separator: " · ")
                                : item.year > 0 ? "\(item.year) · \(item.kind)" : item.kind
                            Text(description).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted).lineLimit(2)
                        }
                    }
                    .foregroundStyle(focused ? ScreenroomTheme.cream : ScreenroomTheme.text)
                    .frame(width: width, alignment: .leading)
                }
            }.contentShape(Rectangle())
        }
        .buttonStyle(PosterButtonStyle())
        .focusEffectDisabled()
        .focused($navigationFocus, equals: focus)
        .id(row == nil ? item.id : focus)
        .accessibilityLabel([labels.heading, labels.subtitle, item.playbackAccessibility].filter { !$0.isEmpty }.joined(separator: ", "))
        .accessibilityIdentifier("card.\(item.id)")
    }

    private func grid(_ items: [CatalogItem], compact: Bool, parent: CatalogItem? = nil) -> some View {
        let minimum = parent?.kind == "Season" ? (compact ? 232 : ScreenroomTheme.wideWidth * 0.84) : (compact ? 130 : ScreenroomTheme.posterWidth)
        return LazyVGrid(columns: [GridItem(.adaptive(minimum: minimum), spacing: ScreenroomTheme.gap, alignment: .top)], alignment: .leading, spacing: 26) {
            ForEach(items) { item in card(item, seasonContext: item.isSeasonChild(of: parent)) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .scrollTargetLayout()
        #if os(tvOS)
        .focusSection()
        #endif
    }

    private func detail(_ item: CatalogItem, width: CGFloat, compact: Bool) -> some View {
        let loaded = catalog.detail?.id == item.id
        let displayed = item.detailSelection(selectedEpisode, children: loaded ? catalog.children : [], hint: episodeHint)
        return VStack(alignment: .leading, spacing: 28) {
            if width >= 640 {
                HStack(alignment: .top, spacing: 30) {
                    PosterView(item: displayed).id("poster.\(displayed.id)").frame(width: ScreenroomTheme.detailPosterWidth, height: ScreenroomTheme.detailPosterWidth * 1.5)
                    detailSummary(displayed).frame(maxWidth: .infinity, alignment: .leading)
                }
                #if os(tvOS)
                .focusSection()
                #endif
            } else {
                HStack(alignment: .center, spacing: 18) {
                    PosterView(item: displayed).id("poster.\(displayed.id)").frame(width: 114, height: 171)
                    titleInfo(displayed)
                }
                titleActions(displayed)
            }
            if loaded {
                if item.kind == "Series" || item.kind == "Season" {
                    if item.kind == "Season" { episodes(item, compact: compact) }
                    if item.kind == "Series" {
                        Text("Seasons").font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.bright)
                            .accessibilityAddTraits(.isHeader)
                        CatalogRail {
                            LazyHStack(alignment: .top, spacing: ScreenroomTheme.gap) {
                                ForEach(catalog.children) { season in
                                    card(season, width: compact ? 136 : ScreenroomTheme.posterWidth)
                                }
                            }.padding(8)
                        }
                        #if os(tvOS) || os(macOS)
                        .focusSection()
                        #endif
                    }
                    if catalog.children.isEmpty && !catalog.loading && catalog.error.isEmpty {
                        Text(item.kind == "Series" ? "No seasons are available." : "No episodes are available.")
                            .foregroundStyle(.secondary).accessibilityIdentifier("catalog.empty")
                    }
                    if item.kind == "Series" { loadMore(search: false, shown: (catalog.children.count, "season", "seasons")) }
                }
                if item.kind == "Season", let record = displayed.record { ProviderRow(record: record).id(displayed.id) }
                if displayed.isSeasonChild(of: item) {
                    episodeCredits(displayed, compact: compact)
                } else if !catalog.credits.isEmpty {
                    portraits("Crew", catalog.credits.filter { $0.department.lowercased() != "cast" }, compact: compact)
                    portraits("Cast", catalog.credits.filter { $0.department.lowercased() == "cast" }, compact: compact)
                }
            } else if catalog.loading {
                if item.kind == "Season" || item.kind == "Series" {
                    CatalogSkeleton(shape: item.kind == "Season" ? .wide : .titles, compact: compact)
                }
                CatalogSkeleton(shape: .people, compact: compact)
            }
        }.frame(maxWidth: ScreenroomTheme.detailMaxWidth, alignment: .leading).id(item.id)
    }

    private func portraits(_ title: String, _ people: [Credit], compact: Bool) -> some View {
        PeopleView(title: title, people: people, compact: compact, focus: $navigationFocus,
                   restored: catalog.navigationMemory.focus(for: viewKey), select: pickPerson)
    }

    private func episodes(_ season: CatalogItem, compact: Bool) -> some View {
        let width = compact ? 146 : ScreenroomTheme.wideWidth * 0.65
        return VStack(alignment: .leading, spacing: 6) {
            Text("Episodes").font(ScreenroomTheme.section).foregroundStyle(ScreenroomTheme.bright)
                .accessibilityAddTraits(.isHeader)
            CatalogRail {
                LazyHStack(alignment: .top, spacing: ScreenroomTheme.gap) {
                    Button {
                        cancelWatch()
                        selectedEpisode = nil
                        episodeHint = nil
                        episodeAnchor = nil
                        pageFocus = nil
                        catalog.navigationMemory.remember(viewKey, focus: "season.overview")
                        navigationFocus = "season.overview"
                    } label: {
                        VStack(alignment: .leading, spacing: 9) {
                            PosterView(item: season).aspectRatio(16.0 / 9, contentMode: .fit)
                                .artworkFocus(navigationFocus == "season.overview")
                                .overlay(alignment: .topLeading) { selectionBadge(selectedEpisode == nil) }
                            Text("Season overview").font(ScreenroomTheme.body.weight(.semibold)).lineLimit(2, reservesSpace: true)
                        }.frame(width: width, alignment: .leading)
                    }
                    .buttonStyle(PosterButtonStyle()).focusEffectDisabled()
                    .focused($navigationFocus, equals: "season.overview")
                    .id("season.overview")
                    .accessibilityLabel("Season overview, \(season.title)")
                    .accessibilityIdentifier("season.overview")
                    .accessibilityAddTraits(selectedEpisode == nil ? .isSelected : [])
                    ForEach(catalog.children) { episode in
                        let selected = selectedEpisode == episode.id
                        card(episode, width: width, seasonContext: true)
                            .overlay(alignment: .topLeading) {
                                selectionBadge(selected)
                            }
                            .accessibilityAddTraits(selected ? .isSelected : [])
                            .accessibilityHint("Show episode details")
                    }
                }.scrollTargetLayout().padding(8)
            }
            .scrollPosition(id: $episodePosition, anchor: .center)
            loadMore(search: false, shown: (catalog.children.count, "episode", "episodes"))
        }
        .id("season.episodes")
        #if os(tvOS)
        .focusSection()
        #endif
    }

    @ViewBuilder private func selectionBadge(_ selected: Bool) -> some View {
        if selected {
            SelectionDot().padding(8).background(.black.opacity(0.9), in: Circle())
                .padding(6).accessibilityHidden(true).allowsHitTesting(false)
        }
    }

    private var episodeCreditRequest: CatalogStore.EpisodeCreditRequest? {
        guard let selectedEpisode, path.last?.id == catalog.detail?.id, playback == nil else { return nil }
        return catalog.episodeCreditRequest(for: selectedEpisode, attempt: creditAttempt)
    }

    private func episodeCredits(_ item: CatalogItem, compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if let request = episodeCreditRequest, request.episode == item.id {
                if let result = creditResult, result.request == request {
                    if result.error.isEmpty {
                        portraits("Episode crew", result.people.filter { $0.department.lowercased() != "cast" }, compact: compact)
                        portraits("Episode cast", result.people.filter { $0.department.lowercased() == "cast" }, compact: compact)
                    } else {
                        Text(result.error).foregroundStyle(ScreenroomTheme.error)
                        Button("Retry episode credits") { creditAttempt += 1 }
                            .accessibilityIdentifier("episode.credits.retry")
                    }
                } else {
                    LoadingLabel("Loading episode credits…")
                    CatalogSkeleton(shape: .people, compact: compact)
                }
            }
        }
    }

    private func detailSummary(_ item: CatalogItem) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            titleInfo(item)
            titleActions(item)
        }
    }

    private func titleInfo(_ item: CatalogItem) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            let stable = path.last?.kind == "Season"
            heading(item.title).lineLimit(stable ? 2 : 4, reservesSpace: stable).minimumScaleFactor(0.78)
            Text(item.year > 0 ? "\(item.kind) · \(item.year)" : item.kind)
                .foregroundStyle(ScreenroomTheme.muted).accessibilityIdentifier("detail.kind")
            let aired = item.kind == "Episode" && !item.value.releaseDate.isEmpty ? "Aired \(item.value.releaseDate)" : ""
            let metadata = [item.value.subtitle, item.duration, aired].filter { !$0.isEmpty }.joined(separator: " · ")
            if stable || !metadata.isEmpty {
                Text(metadata).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                    .lineLimit(2, reservesSpace: stable)
            }
            if !stable, let record = item.record { ProviderRow(record: record) }
        }
    }

    private func presence() -> DeviceAction {
        var action = DeviceAction.request("pulse", state: "idle")
        action.name = AppleSession.platform
        if let playback, let playing, let current = playback.session, !playback.closed {
            action.sessionId = current.sessionId
            action.itemId = playing.id
            action.title = playing.title
            action.state = playback.paused ? "paused" : "playing"
            action.durationMs = UInt32(clamping: playback.duration)
            action.positionMs = UInt32(clamping: playback.position)
            if action.durationMs > 0 { action.positionMs = min(action.positionMs, action.durationMs) }
        }
        return action
    }

    private func receive(_ command: DeviceAction) async {
        guard !Task.isCancelled, phase == .active, session.catalog === catalog else { return }
        if command.operation == "play" {
            guard !command.itemId.isEmpty else { return }
            let revision = catalog.jellyfinProfile.revision
            let navigation = navigationGeneration
            let old = playback
            if let old, old.closed && !old.canReleaseAfterStop { return }
            let scope = SourceLibraryScope(sourceId: catalog.scope.sourceId, libraryId: "")
            do {
                let titles = try await catalog.ancestors(for: command.itemId, in: scope)
                guard !Task.isCancelled, phase == .active, session.catalog === catalog, revision == catalog.jellyfinProfile.revision,
                      navigation == navigationGeneration, playback === old, let title = titles.last, title.id == command.itemId,
                      title.kind == "Movie" || title.kind == "Episode" else { return }
                if let old {
                    await old.close(reason: "player_exit")
                    guard old.canReleaseAfterStop else { return }
                }
                guard !Task.isCancelled, phase == .active, session.catalog === catalog, revision == catalog.jellyfinProfile.revision,
                      playback === old else { return }
                remoteItem = nil
                showingSynopsis = false
                go("Home")
                if title.isSeasonChild(of: titles.dropLast().last) {
                    setPath(Array(titles.dropLast()))
                    selectedEpisode = title.id
                    episodeHint = title
                } else { setPath(titles) }
                play(title, policy: .resume, scope: scope)
            } catch {
                if !Task.isCancelled { remoteNotice = "Couldn’t open this title." }
            }
            return
        }
        guard let player = playback, !player.closed, !command.sessionId.isEmpty,
              player.session?.sessionId == command.sessionId else { return }
        switch command.operation {
        case "stop":
            await player.close(reason: "player_exit")
            guard session.catalog === catalog, playback === player else { return }
            if player.canReleaseAfterStop {
                playback = nil
                playing = nil
                reload()
            }
            remoteNotice = command.message.isEmpty ? "Playback stopped remotely." : command.message
        case "pause", "resume":
            if player.paused != (command.operation == "pause") { await player.toggle() }
        case "seek": await player.seek(to: Int64(command.positionMs))
        default: break
        }
    }

    private func play(_ item: CatalogItem, policy: PlaybackStartPolicy, scope: SourceLibraryScope? = nil) {
        guard let client = catalog.client else { return }
        cancelWatch()
        catalog.navigationMemory.remember(viewKey, focus: "detail.play")
        playing = item
        playback = NativePlayback(client: client, itemID: item.id, scope: scope ?? catalog.scope, startPolicy: policy,
            progress: item.progress, runtime: item.value.runtime?.seconds)
    }

    private func endPlayback() {
        if let playback { Task { await playback.close(reason: "profile_changed") } }
        playback = nil
        playing = nil
    }

    private func cancelWatch() {
        watchGeneration += 1
        if !submittingWatch {
            watchTask?.cancel()
            watchTask = nil
        }
        watchTarget = nil
        watchConfirmation = nil
        watchMessage = ""
        watchFailed = false
    }

    private func changeWatch(_ item: CatalogItem, watched: Bool, confirmed: WatchChange? = nil) {
        guard !submittingWatch else { return }
        cancelWatch()
        let operation = watchGeneration
        let profile = catalog.jellyfinProfile.revision
        let scope = catalog.scope
        watchTarget = item.id
        watchTask = Task {
            var submitted = false
            defer {
                if submitted || operation == watchGeneration { watchTask = nil }
                if submitted {
                    submittingWatch = false
                    if profile == catalog.jellyfinProfile.revision, scope.sourceId == catalog.scope.sourceId {
                        episodeHint = nil
                        catalog.invalidate()
                        watchRevision += 1
                    }
                }
            }
            do {
                let change: WatchChange
                if let confirmed { change = confirmed }
                else { change = try await catalog.watchChange(for: item, watched: watched) }
                guard operation == watchGeneration, !Task.isCancelled else { return }
                guard change.plan.count > 0 else { watchFailed = true; watchMessage = "No linked titles to update."; return }
                if confirmed == nil && (change.needsConfirmation || item.value.watched == nil) {
                    watchConfirmation = change
                    return
                }
                submitted = true
                submittingWatch = true
                let result = try await catalog.apply(change)
                guard operation == watchGeneration, !Task.isCancelled else { return }
                watchFailed = result.failed > 0
                watchMessage = watchFailed ? "\(result.updated) updated, \(result.failed) failed." : "\(result.updated) updated."
            } catch {
                guard operation == watchGeneration, !Task.isCancelled else { return }
                watchFailed = true
                if submitted {
                    watchMessage = "Update unconfirmed. Check status before retrying."
                } else {
                    watchMessage = OperationTimeout.matches(error) ? "Status check timed out." : "Couldn’t check watched status."
                }
            }
        }
    }

    private func watchActions(_ item: CatalogItem) -> some View {
        let watched = !item.watched
        let current = watchTarget == item.id
        let busy = current && watchTask != nil
        let message = current ? watchMessage : ""
        let action = item.value.watched == nil ? "Change watched status" : watched ? "Mark watched" : "Mark unwatched"
        let icon = message.isEmpty ? (watched ? "eye.fill" : "eye.slash.fill") : watchFailed ? "exclamationmark.circle.fill" : "checkmark"
        return Button { changeWatch(item, watched: watched) } label: {
            Group {
                if busy { ProgressView() }
                else {
                    Image(systemName: icon).font(ScreenroomTheme.body.bold())
                        .foregroundStyle(current && watchFailed ? ScreenroomTheme.error : ScreenroomTheme.cream)
                }
            }.frame(width: ScreenroomTheme.controlSize)
        }
        .buttonStyle(DotButtonStyle(kind: .tab))
        .accessibilityLabel(action)
        .accessibilityValue(busy ? "Updating" : message)
        .accessibilityIdentifier("watch.\(item.id).\(watched)")
        .disabled(watchTask != nil || catalog.loading || catalog.client == nil)
        .task(id: message) {
            guard !message.isEmpty, !watchFailed else { return }
            do { try await Task.sleep(for: .seconds(3)) } catch { return }
            if watchTarget == item.id && watchMessage == message { watchMessage = "" }
        }
        .alert("Change watched status?", isPresented: Binding(get: { watchConfirmation?.item.id == item.id },
            set: { if !$0 && watchConfirmation?.item.id == item.id { watchConfirmation = nil } }),
            presenting: watchConfirmation) { change in
                Button(change.watched ? "Mark watched" : "Mark unwatched") {
                    changeWatch(item, watched: change.watched, confirmed: change)
                }
                if item.value.watched == nil {
                    Button("Mark unwatched") { changeWatch(item, watched: false, confirmed: change.setting(false)) }
                }
                Button("Cancel", role: .cancel) {}
        } message: { change in
            Text("\(item.title) · \(change.plan.count) \(change.plan.count == 1 ? "title" : "titles"). This may reset playback progress.")
        }
        #if os(tvOS)
        .tint(nil)
        #endif
    }

    private func titleActions(_ item: CatalogItem) -> some View {
        let stable = path.last?.kind == "Season"
        let playable = item.kind == "Movie" || item.kind == "Episode"
        let resume = item.progress.map { $0 > 0 && $0 < 100 } ?? false
        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                if playable || item.kind == "Series" || item.kind == "Season" { watchActions(item) }
                if playable {
                    Button { play(item, policy: .resume) } label: {
                        HStack(spacing: 8) {
                            DotGlyph(symbol: "play.fill", size: 25 * ScreenroomTheme.scale)
                            Text(resume ? "Resume" : "Play").lineLimit(1).minimumScaleFactor(0.75)
                        }
                    }
                    .buttonStyle(DotButtonStyle(kind: .primary))
                    .accessibilityIdentifier("detail.play")
                    .focused($navigationFocus, equals: "detail.play")
                    .id("detail.play")
                    if resume {
                        Button { play(item, policy: .beginning) } label: {
                            Image(systemName: "arrow.counterclockwise").frame(width: ScreenroomTheme.controlSize)
                        }.buttonStyle(DotButtonStyle(kind: .tab)).accessibilityLabel("Start over")
                            .focused($navigationFocus, equals: "detail.restart")
                    }
                    if session.account != nil {
                        Button { remoteItem = item } label: {
                            Image(systemName: "tv").frame(minWidth: 24)
                        }.buttonStyle(DotButtonStyle(kind: .tab))
                            .accessibilityLabel("Play on another device")
                            .accessibilityIdentifier("detail.remote")
                    }
                }
            }.disabled(catalog.client == nil || watchTask != nil || catalog.loading)
            if watchTarget == item.id && !watchMessage.isEmpty {
                Text(watchMessage).font(ScreenroomTheme.caption)
                    .foregroundStyle(watchFailed ? ScreenroomTheme.error : ScreenroomTheme.status)
                    .accessibilityIdentifier("watch.result")
            } else if resume, let progress = item.progress {
                HStack {
                    Text("\(Int(progress))% complete").font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                    DotLevel(fraction: progress / 100).frame(maxWidth: 180).accessibilityHidden(true)
                }
            } else if stable { Text(" ").font(ScreenroomTheme.caption).accessibilityHidden(true) }
            if stable {
                Button { showingSynopsis = true } label: {
                    Text(item.overview.isEmpty ? " " : item.overview).lineSpacing(4)
                        .lineLimit(3, reservesSpace: true).multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.buttonStyle(DotButtonStyle(kind: .row))
                    .disabled(item.overview.isEmpty).accessibilityHidden(item.overview.isEmpty)
                    .accessibilityHint("Read full synopsis")
                    .sheet(isPresented: $showingSynopsis) {
                        VStack(alignment: .leading, spacing: 20) {
                            Button("Close") { showingSynopsis = false }
                            heading(item.title)
                            ScrollView { Text(item.overview).lineSpacing(4).fixedSize(horizontal: false, vertical: true) }
                        }.padding(ScreenroomTheme.inset)
                    }
            } else if !item.overview.isEmpty {
                Text(item.overview).lineSpacing(4).fixedSize(horizontal: false, vertical: true)
            }
            if item.kind == "Collection" {
                Text("The catalog doesn’t list the titles in this collection.").foregroundStyle(ScreenroomTheme.muted)
            }
        }
    }

    private func selection(_ title: String, selected: Bool, disabled: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                SelectionDot().opacity(selected ? 1 : 0.2)
                Text(title)
            }.padding(.horizontal, 8).frame(minHeight: ScreenroomTheme.controlSize, alignment: .leading)
        }.buttonStyle(DotButtonStyle(kind: .row, selected: selected)).disabled(disabled)
            .accessibilityValue(selected ? "Selected" : "Not selected")
    }

    private func loadMore(search: Bool, shown: (count: Int, singular: String, plural: String)? = nil) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if !(search ? catalog.searchPage.token : catalog.itemPage.token).isEmpty {
                if let shown, shown.count > 0 {
                    Text("\(shown.count) \(shown.count == 1 ? shown.singular : shown.plural) shown")
                        .font(.caption).foregroundStyle(.secondary).accessibilityIdentifier("catalog.loadedCount")
                }
                if !catalog.pageError.isEmpty {
                    Text(catalog.pageError).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.error).accessibilityIdentifier("catalog.pageError")
                }
                Button(catalog.pageError.isEmpty ? "Load more" : "Retry") {
                    let key = viewKey
                    let count = currentItems.count
                    Task {
                        await catalog.loadMore(search: search)
                        if key == viewKey && path.isEmpty { await catalog.findTitles(for: screen, after: count) }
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
            if catalog.pageLoading {
                LoadingLabel("Loading more…")
                CatalogSkeleton(shape: path.last?.kind == "Season" ? .wide : .titles)
            }
        }
    }

    private var currentItems: [CatalogItem] {
        if !path.isEmpty { return catalog.children }
        return screen == "Search" ? catalog.results : catalog.titles(for: screen)
    }

    private var searchPrompt: String {
        if person != nil { return "Filter titles" }
        return mode == .all ? "Titles or people" : "Search \(mode.rawValue.lowercased())"
    }

    private func focusSearchResult() {
        submittedSearch = nil
        if let first = catalog.results.first {
            pageFocus = first.id
        } else if let first = catalog.people.matches.first {
            navigationFocus = "person.People.\(first.id).0"
        } else {
            navigationFocus = "search.query"
        }
    }

    private var searchField: some View {
        TextField(searchPrompt, text: $query).accessibilityIdentifier("search.query")
                .accessibilityLabel("Search \(catalog.libraryTitle(library))")
                .focused($navigationFocus, equals: "search.query")
                .submitLabel(.search)
                .onSubmit {
                    if settled == viewKey { focusSearchResult() }
                    else { submittedSearch = viewKey }
                }
                .textFieldStyle(.plain)
                .focusEffectDisabled()
                .foregroundStyle(ScreenroomTheme.bright)
                #if os(tvOS)
                // tvOS draws a white capsule even for plain text fields. Keep its keyboard and focus target.
                .clipped()
                .overlay {
                    HStack(spacing: 12) {
                        Text(query.isEmpty ? searchPrompt : query)
                            .lineLimit(1).truncationMode(.head)
                    }
                    .foregroundStyle(query.isEmpty ? ScreenroomTheme.muted : ScreenroomTheme.bright)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                    .background { ScreenroomTheme.surface.padding(-9) }
                    .allowsHitTesting(false).accessibilityHidden(true)
                }
                #endif
                .padding(.horizontal, 12).frame(minHeight: ScreenroomTheme.controlSize)
                .background { DotField().opacity(0.25).clipShape(RoundedRectangle(cornerRadius: ScreenroomTheme.controlRadius)) }
                .overlay {
                    RoundedRectangle(cornerRadius: ScreenroomTheme.controlRadius)
                        .strokeBorder(navigationFocus == "search.query" ? ScreenroomTheme.cream : ScreenroomTheme.hairline)
                        .allowsHitTesting(false)
                }
                .task(id: searchEntry) {
                    await Task.yield()
                    guard !Task.isCancelled else { return }
                    if query.isEmpty && person == nil && catalog.navigationMemory.focus(for: viewKey) == nil {
                        navigationFocus = "search.query"
                    }
                }
                .onChange(of: query) { _, value in
                    if let limit = catalog.capabilities?.maximumQueryLength, value.count > limit { query = String(value.prefix(Int(limit))) }
                    if value.isEmpty && person == nil { settled = nil }
                }
    }

    private func personChip(_ credit: Credit) -> some View {
        Button {
            person = nil
            mode = .all
            query = ""
            settled = nil
            navigationFocus = "search.query"
        } label: {
            HStack {
                Portrait(person: credit, size: 32 * ScreenroomTheme.scale)
                Text(credit.name)
                Image(systemName: "xmark").font(.caption)
            }.padding(.horizontal, 12).frame(minHeight: ScreenroomTheme.controlSize)
                .background(ScreenroomTheme.status.opacity(0.2), in: Capsule())
        }.buttonStyle(DotButtonStyle(kind: .row))
            .focused($navigationFocus, equals: "search.person")
            .accessibilityLabel("Remove \(credit.name) filter").accessibilityIdentifier("search.person")
    }

    private func search(compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            Button(action: backFromSearch) {
                HStack { DotGlyph(symbol: "chevron.left", size: 22 * ScreenroomTheme.scale); Text("Back") }
            }.buttonStyle(DotButtonStyle(kind: .link)).accessibilityIdentifier("search.back")
                .focused($navigationFocus, equals: "search.back")
            heading("Search")
            if compact, let person { personChip(person) }
            HStack {
                DotGlyph(symbol: "magnifyingglass", size: 22 * ScreenroomTheme.scale)
                if !compact, let person { personChip(person) }
                searchField.layoutPriority(1)
                if !query.isEmpty {
                    Button { query = ""; settled = nil; navigationFocus = "search.query" } label: {
                        DotGlyph(symbol: "xmark", size: 18 * ScreenroomTheme.scale).frame(width: ScreenroomTheme.controlSize)
                    }.buttonStyle(DotButtonStyle(kind: .row))
                        .accessibilityLabel("Clear search").accessibilityIdentifier("search.clear")
                        .focused($navigationFocus, equals: "search.clear")
                }
            }.padding(.horizontal, 12).background(ScreenroomTheme.raised, in: RoundedRectangle(cornerRadius: ScreenroomTheme.controlRadius))
            if person == nil {
                HStack(spacing: 8) {
                    ForEach(SearchMode.allCases, id: \.self) { choice in
                        Button(choice.rawValue) { mode = choice; settings = false }
                            .buttonStyle(DotButtonStyle(kind: .tab, selected: mode == choice))
                            .focused($navigationFocus, equals: "search.mode.\(choice.rawValue)")
                            .accessibilityAddTraits(mode == choice ? .isSelected : [])
                            .accessibilityIdentifier("search.mode.\(choice.rawValue)")
                    }
                    Button { settings.toggle() } label: {
                        HStack {
                            DotGlyph(symbol: "gearshape", size: 22 * ScreenroomTheme.scale)
                            if !compact { Text(settings ? "Hide filters" : "Filters") }
                        }.frame(minWidth: ScreenroomTheme.controlSize)
                    }.buttonStyle(DotButtonStyle(kind: .tab, selected: settings))
                        .focused($navigationFocus, equals: "search.options")
                        .accessibilityLabel(settings ? "Hide search settings" : "Show search settings")
                        .accessibilityIdentifier("search.options")
                }
                #if os(tvOS)
                .frame(maxWidth: .infinity, alignment: .leading)
                .focusSection()
                #endif
                if settings { searchSettings }
            }
            searchResults(compact: compact)
        }
    }

    private var searchSettings: some View {
        VStack(alignment: .leading, spacing: 12) {
            Divider()
            Text("Library").font(ScreenroomTheme.body.weight(.semibold)).accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading) {
                selection("All libraries", selected: library == "all") { library = "all" }
                ForEach(catalog.libraries.filter { $0.id != "all" }, id: \.id) { value in
                    selection(value.title, selected: library == value.id) { library = value.id }
                }
            }
            if mode != .people { titleSettings }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background(ScreenroomTheme.surface, in: RoundedRectangle(cornerRadius: ScreenroomTheme.controlRadius))
        .overlay(RoundedRectangle(cornerRadius: ScreenroomTheme.controlRadius).strokeBorder(ScreenroomTheme.hairline).allowsHitTesting(false))
    }

    @ViewBuilder private var titleSettings: some View {
            Text("Catalog").font(ScreenroomTheme.body.weight(.semibold)).accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading) {
                ForEach(catalog.capabilities?.sources ?? [], id: \.self) { source in
                    selection(choiceLabel(source), selected: options.source == source) { options.source = source; saveSettings() }
                        .accessibilityIdentifier("search.source.\(choiceLabel(source))")
                }
            }
            Text("Some results may be unavailable to play.")
                .font(.caption).foregroundStyle(.secondary)
            Text("Media types").font(ScreenroomTheme.body.weight(.semibold)).accessibilityAddTraits(.isHeader)
            ViewThatFits(in: .horizontal) {
                HStack { typeChoices }
                VStack(alignment: .leading) { typeChoices }
            }
            Text("Search methods").font(ScreenroomTheme.body.weight(.semibold)).accessibilityAddTraits(.isHeader)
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
    }

    @ViewBuilder
    private func searchResults(compact: Bool) -> some View {
        let scope = catalog.libraryTitle(library)
        if person == nil && query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let target = mode == .people ? "a name" : mode == .titles ? "a title" : "a title or name"
            searchStatus("Enter \(target) to search \(scope).")
        } else if catalog.error.isEmpty || failedOpen != nil || !catalog.people.matches.isEmpty {
            if settled != viewKey || catalog.loading {
                LoadingLabel("Searching…").accessibilityIdentifier("search.status")
                if mode != .titles { CatalogSkeleton(shape: .people, compact: compact) }
                if mode != .people { CatalogSkeleton(compact: compact, rows: 2) }
            } else {
                if !catalog.searchDegradation.isEmpty {
                    Text("Search by meaning is unavailable. Other search methods still work.")
                        .font(.caption).foregroundStyle(.secondary).accessibilityIdentifier("search.degradation")
                }
                portraits("People", catalog.people.matches, compact: compact)
                if !catalog.people.error.isEmpty {
                    Text(catalog.people.error).foregroundStyle(ScreenroomTheme.error)
                    if catalog.people.page.token.isEmpty { Button("Retry people") { reload() } }
                }
                if !catalog.people.page.token.isEmpty {
                    Button(catalog.people.error.isEmpty ? "Load more people" : "Retry people") {
                        Task { await catalog.loadMorePeople() }
                    }.disabled(catalog.pageLoading).accessibilityIdentifier("search.people.more")
                }
                if catalog.results.isEmpty && catalog.people.matches.isEmpty && catalog.people.error.isEmpty {
                    searchStatus("No matches in \(scope). Try a different search.")
                } else if !catalog.results.isEmpty {
                    searchStatus("Results in \(scope) · \(catalog.results.count) titles loaded")
                    grid(catalog.results, compact: compact)
                } else if !catalog.people.matches.isEmpty {
                    searchStatus("Results in \(scope) · \(catalog.people.matches.count) people loaded")
                }
                loadMore(search: true)
            }
        }
    }

    private func searchStatus(_ text: String) -> some View {
        Text(text).foregroundStyle(ScreenroomTheme.muted).accessibilityIdentifier("search.status")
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

private struct EpisodePlayer: View {
    let playback: NativePlayback
    let item: CatalogItem
    let catalog: CatalogStore
    let autoplay: Bool
    let exit: () -> Void
    let advance: (CatalogItem, [CatalogItem]?) -> Void
    @Environment(\.scenePhase) private var phase
    @State private var countdown = EpisodeCountdown()
    @State private var next: (episode: CatalogItem, path: [CatalogItem]?)?
    @State private var loaded = false
    @State private var failure = ""
    @State private var attempt = 0
    @State private var departed = false

    private func leave() {
        guard !departed else { return }
        departed = true
        countdown.cancel()
        exit()
    }

    private func playNext() {
        guard !departed, let next, phase == .active else { return }
        departed = true
        countdown.cancel()
        advance(next.episode, next.path)
    }

    var body: some View {
        ZStack {
            if item.kind == "Episode" && playback.finished {
                VStack(spacing: 20) {
                    if let next {
                        Text("Next episode").font(ScreenroomTheme.section)
                        Text([next.episode.labels().number, next.episode.title].filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(ScreenroomTheme.heading).multilineTextAlignment(.center).lineLimit(3)
                        if autoplay && !countdown.dismissed {
                            Text("Playing in \(countdown.remaining) seconds").monospacedDigit()
                                .accessibilityIdentifier("next.countdown")
                            DotLevel(fraction: Double(countdown.remaining) / 10).frame(maxWidth: 240).accessibilityHidden(true)
                        }
                        Button("Play now", action: playNext)
                            .buttonStyle(DotButtonStyle(kind: .primary))
                            .accessibilityIdentifier("next.play")
                            .disabled(phase != .active)
                            .task(id: autoplay) {
                                while autoplay && !Task.isCancelled && !countdown.dismissed {
                                    do { try await Task.sleep(for: .seconds(1)) } catch { return }
                                    guard !Task.isCancelled, !departed else { return }
                                    if countdown.tick(active: phase == .active) { playNext() }
                                }
                            }
                    } else if !failure.isEmpty {
                        Text(failure)
                        Button("Retry") { failure = ""; attempt += 1 }
                    } else if loaded {
                        Color.clear.frame(height: 1).onAppear(perform: leave)
                    } else { LoadingLabel("Checking for the next episode…") }
                    Button("Back to season", action: leave).accessibilityIdentifier("next.back")
                }
                .padding().frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(ScreenroomTheme.content.ignoresSafeArea())
                #if os(tvOS) || os(macOS)
                .onExitCommand(perform: leave)
                #endif
            } else {
                NativePlaybackView(playback: playback, title: item.title, exit: leave)
            }
        }
        .task(id: attempt) {
            guard item.kind == "Episode" else { return }
            do {
                let result = try await catalog.nextEpisode(after: item)
                guard !Task.isCancelled, !departed else { return }
                next = result
                loaded = true
            } catch {
                guard !Task.isCancelled, !departed else { return }
                failure = OperationTimeout.matches(error) ? "Checking for the next episode timed out." : "Couldn’t load the next episode."
            }
        }
        .onChange(of: phase) { _, phase in
            if phase != .active { countdown.cancel() }
        }
        .onDisappear {
            departed = true
            countdown.cancel()
        }
    }
}

private struct PosterButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .multilineTextAlignment(.leading)
            .opacity(configuration.isPressed ? 0.76 : 1)
    }
}

private extension View {
    func artworkFocus(_ focused: Bool) -> some View {
        overlay {
            if focused {
                RoundedRectangle(cornerRadius: ScreenroomTheme.radius + 4)
                    .stroke(ScreenroomTheme.cream, lineWidth: 3 * ScreenroomTheme.scale).padding(-4)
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
                Text(labels.primary.isEmpty ? item.title : labels.primary)
                    .font(ScreenroomTheme.body.weight(.semibold)).foregroundStyle(ScreenroomTheme.bright).lineLimit(2)
                let sub = [labels.number, labels.subtitle].filter { !$0.isEmpty }.joined(separator: " · ")
                if !sub.isEmpty { Text(sub).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted).lineLimit(2) }
                Spacer(minLength: 8)
                if let progress = item.progress {
                    Text("\(Int(progress))% complete").font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                    DotLevel(fraction: progress / 100).accessibilityHidden(true)
                }
            }
            .padding(14 * ScreenroomTheme.scale)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let art = item.artwork {
                CoreImage(url: art.url).scaledToFill()
                    .frame(width: posterWidth, height: posterWidth * 1.5).clipped()
            }
        }
        .frame(width: width)
        .frame(minHeight: posterWidth * 1.5)
        .background(ScreenroomTheme.surface)
        .overlay(alignment: .topTrailing) { if let watched = item.value.watched { WatchedBadge(watched: watched) } }
        .clipShape(RoundedRectangle(cornerRadius: ScreenroomTheme.radius))
        .overlay(RoundedRectangle(cornerRadius: ScreenroomTheme.radius).strokeBorder(ScreenroomTheme.hairline))
    }
}

private struct WatchedBadge: View {
    let watched: Bool
    var body: some View {
        HStack(spacing: 3 * ScreenroomTheme.scale) {
            ForEach(0..<3, id: \.self) { _ in
                Circle().fill(watched ? ScreenroomTheme.cream : Color.clear)
                    .overlay(Circle().strokeBorder(ScreenroomTheme.cream, lineWidth: ScreenroomTheme.scale))
                    .frame(width: 7 * ScreenroomTheme.scale, height: 7 * ScreenroomTheme.scale)
            }
        }.padding(6).background(.black.opacity(0.84), in: Capsule())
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
                ScreenroomTheme.surface
                Text(item.labels(seasonContext: seasonContext).heading.isEmpty ? item.title : item.labels(seasonContext: seasonContext).heading)
                    .font(ScreenroomTheme.body.weight(.semibold)).multilineTextAlignment(.center).lineLimit(5)
                    .foregroundStyle(ScreenroomTheme.muted).padding(12)
                if let art = item.artwork {
                    CoreImage(url: art.url, onLoad: { loaded = $0 }).scaledToFill()
                        .frame(width: width, height: geometry.size.height).clipped()
                }
                if let progress = item.progress {
                    VStack {
                        Spacer()
                        DotLevel(fraction: progress / 100).padding(6).background(.black.opacity(0.72))
                    }
                }
            }
            .frame(width: width, height: geometry.size.height)
            .overlay(alignment: .topTrailing) {
                if let watched = item.value.watched { WatchedBadge(watched: watched) }
            }
            .clipShape(RoundedRectangle(cornerRadius: ScreenroomTheme.radius))
        }
            .accessibilityElement(children: .ignore)
            .accessibilityIdentifier(artworkStatus)
            .accessibilityLabel([item.labels(seasonContext: seasonContext).heading, item.kind == "Episode" ? item.title : "", item.artwork == nil ? "No poster" : "Poster", item.playbackAccessibility].filter { !$0.isEmpty }.joined(separator: ", "))
            .accessibilityValue(item.artwork.map { catalog.failedArtwork.contains($0.url) ? "Artwork unavailable" : "" } ?? "")
    }
}

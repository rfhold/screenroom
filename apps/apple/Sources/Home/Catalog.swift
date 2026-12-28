import Foundation
import CryptoKit
import Observation

struct MetadataRecord {
    let date: String
    let rating: Rating?
    let providers: [ProviderReference]
    let retrievedAt: String
    var score: String {
        guard let rating, rating.value.isFinite, rating.scale.isFinite, rating.scale > 0,
              rating.value >= 0, rating.value <= rating.scale else { return "—" }
        return rating.votes == 0 ? "Unrated" : String(format: "%.1f/%g", rating.value, rating.scale)
    }
    var ratingDetail: String {
        guard let rating else { return "No rating available." }
        return "\(rating.provider) user rating: \(score) · \(rating.votes.map { "\($0) votes" } ?? "Vote count not available")."
    }
}

func externalURL(_ value: String) -> URL? {
    guard let url = URL(string: value), ["https", "http"].contains(url.scheme?.lowercased()),
          url.host?.isEmpty == false, url.user == nil, url.password == nil,
          !value.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) else { return nil }
    return url
}

func providerLink(_ provider: ProviderReference) -> URL? {
    let pattern: String
    switch provider.provider.lowercased() {
    case "imdb": pattern = #"^https://(www\.)?imdb\.com/title/tt[0-9]+/?$"#
    case "tmdb": pattern = #"^https://(www\.)?themoviedb\.org/(movie|tv)/[0-9]+/?$"#
    default: return nil
    }
    guard provider.url.range(of: pattern, options: .regularExpression) != nil else { return nil }
    return externalURL(provider.url)
}

func searchMethodLabel(_ value: String) -> String {
    switch value {
    case "text": "Keyword match"
    case "fuzzy": "Similar spellings"
    case "semantic": "Search by meaning"
    default: choiceLabel(value)
    }
}

func choiceLabel(_ value: String) -> String {
    switch value {
    case "all": "All catalogs"
    case "jellyfin": "Jellyfin"
    case "text": "Text"
    case "fuzzy": "Fuzzy"
    case "semantic": "Semantic"
    case "title_only": "Title only"
    case "Movie": "Movies"
    case "Series": "Shows"
    case "Episode": "Episodes"
    default: value
    }
}

func searchType(_ value: String) -> String {
    switch value.lowercased() {
    case "movie": "Movie"
    case "series": "Series"
    case "episode": "Episode"
    default: value
    }
}

struct CatalogItem: Identifiable, Hashable {
    static let browseKinds = ["Movies": "Movie", "Shows": "Series", "Collections": "Collection"]
    private static let episodePattern = try? NSRegularExpression(pattern: #"^(?:(.+) · )?S(\d+)\s*E(\d+)(?: · .*)?$"#)
    let value: Item
    var id: String { value.id }
    var title: String { value.title }
    var kind: String { value.kind == "collection" ? "Collection" : value.kind }
    var year: Int { Int(value.year) }
    var meta: String { value.subtitle.isEmpty ? value.runtime?.display ?? "" : value.subtitle }
    var overview: String { value.overview }
    var parent: String? { value.parentId }
    var progress: Double? { value.progressPercent.map(Double.init) }
    var watched: Bool { value.watched == true }
    var playbackAccessibility: String {
        ([value.watched.map { $0 ? "Watched" : "Unwatched" }, value.progressPercent.map { "Playback progress \($0)%" }].compactMap { $0 }).joined(separator: ", ")
    }
    var cardAccessibility: String { [title, kind, meta, playbackAccessibility].filter { !$0.isEmpty }.joined(separator: ", ") }
    func labels(seasonContext: Bool = false) -> CardLabels {
        guard kind == "Episode" else { return CardLabels(primary: title, number: "", subtitle: kind == "Movie" && year > 0 ? String(year) : meta) }
        let trimmed = meta.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let regex = Self.episodePattern,
              let match = regex.firstMatch(in: trimmed, range: NSRange(trimmed.startIndex..., in: trimmed)) else {
            return CardLabels(primary: "Episode", number: "", subtitle: title)
        }
        let text = trimmed as NSString
        func part(_ n: Int) -> String { match.range(at: n).location == NSNotFound ? "" : text.substring(with: match.range(at: n)) }
        func padded(_ value: String) -> String { value.count < 2 ? "0" + value : value }
        let episode = "E" + padded(part(3))
        return CardLabels(primary: seasonContext ? "" : part(1), number: seasonContext ? episode : "S" + padded(part(2)) + ":" + episode, subtitle: title)
    }
    func isSeasonChild(of parent: CatalogItem?) -> Bool {
        parent?.kind == "Season" && kind == "Episode" && self.parent == parent?.id
    }
    func detailSelection(_ selected: String?, children: [CatalogItem], hint: CatalogItem?) -> CatalogItem {
        guard kind == "Season", let selected else { return self }
        let matchingHint = hint.flatMap { $0.id == selected && $0.isSeasonChild(of: self) ? $0 : nil }
        guard let child = children.first(where: { $0.id == selected && $0.isSeasonChild(of: self) }) else {
            return matchingHint ?? self
        }
        guard child.progress == nil, let progress = matchingHint?.value.progressPercent else { return child }
        var value = child.value
        value.progressPercent = progress
        return CatalogItem(value: value)
    }
    var duration: String {
        if let display = value.runtime?.display, !display.isEmpty { return display }
        guard let seconds = value.runtime?.seconds, seconds > 0 else { return "" }
        let minutes = max(1, seconds / 60)
        return minutes < 60 ? "\(minutes)m" : "\(minutes / 60)h \(minutes % 60)m"
    }
    func orderedChildren(_ children: [CatalogItem]) -> [CatalogItem] {
        var numbered: [(Int, CatalogItem)] = []
        for child in children {
            guard child.parent == id else { return children }
            let number: Int?
            if child.isSeasonChild(of: self) {
                let label = child.labels(seasonContext: true).number
                number = label.hasPrefix("E") ? Int(label.dropFirst()) : nil
            } else if kind == "Series" && child.kind == "Season" {
                let parts = child.title.split(whereSeparator: \.isWhitespace)
                number = parts.count == 2 && parts[0].lowercased() == "season" ? Int(parts[1]) : nil
            } else { return children }
            guard let number, number >= 0 else { return children }
            numbered.append((number, child))
        }
        return numbered.sorted { $0.0 < $1.0 }.map(\.1)
    }
    var rights: String { [value.titleRights?.label, value.titleRights?.note].compactMap { $0 }.joined(separator: " · ") }
    var rightsSource: String { value.titleRights?.source ?? "" }
    var attribution: String? { value.titleRights?.attribution }
    var licenseURL: String? { value.titleRights?.licenseUrl.isEmpty == false ? value.titleRights?.licenseUrl : nil }
    var artwork: Artwork? { value.artwork }
    var record: MetadataRecord? {
        guard value.rating != nil || !value.providerReferences.isEmpty else { return nil }
        return MetadataRecord(date: value.releaseDate, rating: value.rating, providers: value.providerReferences, retrievedAt: value.metadataRetrievedAt)
    }
}

struct CardLabels: Equatable {
    let primary: String
    let number: String
    let subtitle: String
    var heading: String { [primary, number].filter { !$0.isEmpty }.joined(separator: " · ") }
}

enum SearchMode: String, CaseIterable { case all = "All", titles = "Titles", people = "People" }

struct CatalogNavigationKey: Hashable {
    let screen: String
    let library: String
    let itemID: String
    let query: String
    let source: String
    let types: [String]
    let methods: [String]
    let titleOnly: Bool
    var sourceID: String = ""
    var mode: SearchMode = .titles
    var personID: String = ""
}

struct CatalogNavigationMemory {
    private struct Entry {
        var anchor: String?
        var focus: String?
    }
    private var entries: [CatalogNavigationKey: Entry] = [:]
    private var order: [CatalogNavigationKey] = []
    func anchor(for key: CatalogNavigationKey) -> String? { entries[key]?.anchor }
    func focus(for key: CatalogNavigationKey) -> String? { entries[key]?.focus }
    mutating func forget(_ key: CatalogNavigationKey) {
        entries.removeValue(forKey: key)
        order.removeAll { $0 == key }
    }
    mutating func remember(_ key: CatalogNavigationKey, anchor: String? = nil, focus: String? = nil) {
        var entry = entries[key] ?? Entry()
        if let anchor { entry.anchor = anchor }
        if let focus { entry.focus = focus }
        entries[key] = entry
        order.removeAll { $0 == key }
        order.append(key)
        while order.count > 64 { entries.removeValue(forKey: order.removeFirst()) }
    }
}

func homeRowError(_ code: String) -> String {
    code == "progress_unavailable"
        ? "Couldn’t load your watch progress from Jellyfin."
        : "Couldn’t load these titles."
}

struct ItemPagination {
    var token = ""
    var seen: Set<String> = []
    var pages = 0
    mutating func append(_ batch: [Item], next: String, to values: [CatalogItem]) throws -> [CatalogItem] {
        try merge(batch.map(CatalogItem.init), next: next, into: values, id: \.id)
    }
    mutating func merge<T>(_ batch: [T], next: String, into values: [T], id: KeyPath<T, String>) throws -> [T] {
        guard pages < 512, values.count + batch.count <= 10000,
              next.isEmpty || !seen.contains(next) else { throw CocoaError(.fileReadCorruptFile) }
        var ids = Set(values.map { $0[keyPath: id] })
        let appended = batch.filter { ids.insert($0[keyPath: id]).inserted }
        pages += 1
        if !next.isEmpty { seen.insert(next) }
        token = next
        return values + appended
    }
}

struct PeopleResults {
    var matches: [Credit] = []
    var page = ItemPagination()
    var error = ""

    mutating func append(_ batch: CreditPage) throws {
        matches = try page.merge(batch.credits, next: batch.nextPageToken, into: matches, id: \.id)
    }
}

@MainActor
final class ArtworkLoader {
    private struct Job {
        let fetch: @Sendable () async throws -> Data
        var waiters: [UUID: CheckedContinuation<Data, Error>]
        var task: Task<Void, Never>?
    }
    private var jobs: [String: Job] = [:]
    private var queue: [String] = []
    private var active = 0
    private var cache: [String: Data] = [:]
    private var cacheOrder: [String] = []
    private var cacheBytes = 0
    private(set) var peakActive = 0

    func load(key: String, fetch: @escaping @Sendable () async throws -> Data) async throws -> Data {
        try Task.checkCancellation()
        if let data = cache[key] { return data }
        if let task = jobs[key]?.task, task.isCancelled {
            await task.value
            try Task.checkCancellation()
            return try await load(key: key, fetch: fetch)
        }
        let id = UUID()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                if Task.isCancelled { continuation.resume(throwing: CancellationError()); return }
                if jobs[key] != nil { jobs[key]!.waiters[id] = continuation }
                else {
                    jobs[key] = Job(fetch: fetch, waiters: [id: continuation])
                    queue.append(key)
                }
                pump()
            }
        } onCancel: {
            Task { @MainActor in self.cancel(key: key, id: id) }
        }
    }

    private func cancel(key: String, id: UUID) {
        guard var job = jobs[key], let waiter = job.waiters.removeValue(forKey: id) else { return }
        waiter.resume(throwing: CancellationError())
        jobs[key] = job
        if job.waiters.isEmpty {
            if let task = job.task { task.cancel() }
            else { jobs.removeValue(forKey: key); queue.removeAll { $0 == key } }
        }
    }

    private func pump() {
        while active < 8, !queue.isEmpty {
            let key = queue.removeFirst()
            guard let job = jobs[key] else { continue }
            active += 1; peakActive = max(peakActive, active)
            jobs[key]!.task = Task {
                let result: Result<Data, Error>
                do { result = .success(try await job.fetch()) }
                catch { result = .failure(error) }
                finish(key: key, result: result)
            }
        }
    }

    private func finish(key: String, result: Result<Data, Error>) {
        guard let job = jobs.removeValue(forKey: key) else { return }
        active -= 1
        if case let .success(data) = result, !job.waiters.isEmpty, data.count <= 32 * 1024 * 1024 {
            cache[key] = data; cacheOrder.append(key); cacheBytes += data.count
            while cacheOrder.count > 128 || cacheBytes > 32 * 1024 * 1024 {
                let oldest = cacheOrder.removeFirst()
                cacheBytes -= cache.removeValue(forKey: oldest)?.count ?? 0
            }
        }
        for waiter in job.waiters.values { waiter.resume(with: result) }
        pump()
    }
}

@MainActor @Observable
final class JellyfinProfileStore {
    var sources: [JellyfinSource] = []
    var profiles: [JellyfinProfile] = []
    var source = ""
    var selected = ""
    var link: JellyfinLink?
    var known = false
    var busy = false
    var error = ""
    var status = ""
    var revision = 0
    private var pendingReconciliation = false
    private var writeInFlight = false
    private var generation = 0
    func deactivate() {
        generation += 1
        busy = false
        known = false
    }
    var currentProfile: String {
        guard known else { return "Not confirmed" }
        guard let link else { return "Not linked" }
        return profiles.first { $0.id == link.jellyfinUserId }?.displayName ?? "Linked profile unavailable"
    }

    private func collect<T: Sendable>(_ fetch: @escaping @MainActor @Sendable (Page) async throws -> ([T], String), id: (T) -> String) async throws -> [T] {
        let budget = OperationBudget(.seconds(120))
        var values: [T] = []; var token = ""; var tokens: Set<String> = []; var ids: Set<String> = []
        for _ in 0..<512 {
            let page = Page(size: 100, token: token)
            let (batch, next) = try await budget.run { try await fetch(page) }
            guard values.count + batch.count <= 10000 else { throw CocoaError(.fileReadTooLarge) }
            values += batch.filter { ids.insert(id($0)).inserted }
            if next.isEmpty { return values }
            guard tokens.insert(next).inserted else { throw CocoaError(.fileReadCorruptFile) }
            token = next
        }
        throw CocoaError(.fileReadTooLarge)
    }

    func load(client: Client?, target: String? = nil) async {
        guard !busy, !Task.isCancelled else { return }
        generation += 1
        let current = generation
        busy = true; known = false; error = ""; status = ""; profiles = []
        defer { if current == generation { busy = false } }
        do {
            guard let client else { throw CocoaError(.fileReadUnknown) }
            guard !writeInFlight else {
                self.error = "A previous profile change is still in progress. Retry checks the profile without resending the change."
                return
            }
            client.invalidateReads()
            let values = try await collect({ page in
                let result = try await client.listJellyfinSources(page: page)
                return (result.sources, result.nextPageToken)
            }, id: { $0.id })
            try Task.checkCancellation()
            guard current == generation else { return }
            sources = values
            let wanted = target ?? source
            source = values.contains { $0.id == wanted } ? wanted : values.first?.id ?? ""
            guard !source.isEmpty else { return }
            let requested = source
            let choices = try await collect({ page in
                let result = try await client.listJellyfinProfiles(sourceId: requested, page: page)
                return (result.profiles, result.nextPageToken)
            }, id: { $0.id })
            let mapping = try await OperationBudget(.seconds(120)).run { try await client.getJellyfinLink(sourceId: requested) }
            try Task.checkCancellation()
            guard current == generation else { return }
            profiles = choices; link = mapping; selected = mapping?.jellyfinUserId ?? choices.first?.id ?? ""; known = true
            if pendingReconciliation { pendingReconciliation = false; revision += 1 }
        } catch {
            if !Task.isCancelled && current == generation { self.error = "Couldn’t load Jellyfin profile settings." }
        }
    }

    func change(client: Client?, profile: String?) async {
        guard let client, known, !busy, !source.isEmpty, !Task.isCancelled else { return }
        if let profile, !profiles.contains(where: { $0.id == profile }) { return }
        generation += 1
        let current = generation
        busy = true; known = false; error = ""; status = ""
        pendingReconciliation = true
        let requested = source
        defer { if current == generation { busy = false } }
        var ambiguous = false
        var validReturn = false
        writeInFlight = true
        do {
            if let profile {
                let returned = try await client.setJellyfinLink(sourceId: requested, jellyfinUserId: profile)
                validReturn = returned.sourceId == requested && returned.jellyfinUserId == profile
            } else { validReturn = try await client.clearJellyfinLink(sourceId: requested) == requested }
        } catch { ambiguous = true }
        writeInFlight = false
        // A failed write is ambiguous: only a fresh read may reconcile it.
        guard current == generation, !Task.isCancelled else { return }
        client.invalidateReads()
        do {
            let mapping = try await OperationBudget(.seconds(120)).run { try await client.getJellyfinLink(sourceId: requested) }
            try Task.checkCancellation()
            guard current == generation else { return }
            link = mapping; known = true; selected = mapping?.jellyfinUserId ?? profiles.first?.id ?? ""
            let confirmed = profile == nil ? mapping == nil : mapping?.sourceId == requested && mapping?.jellyfinUserId == profile
            if confirmed && (ambiguous || validReturn) {
                status = profile == nil ? "Jellyfin profile unlinked." : "Jellyfin profile saved."
            } else { error = "Couldn’t confirm the change. Check the current profile below before you try again." }
            pendingReconciliation = false; revision += 1
        } catch {
            if current == generation && !Task.isCancelled { self.error = "Couldn’t confirm the change. Retry checks the profile without resending the change." }
        }
    }
}

struct SearchOptions: Equatable {
    var source = "all"
    var types: Set<String> = []
    var methods: Set<String> = []
    var titleOnly = false
    var coreTypes: SearchTypes { SearchTypes(movie: types.contains("Movie"), series: types.contains("Series"), episode: types.contains("Episode")) }
    var coreMethods: SearchMethods { SearchMethods(titleOnly: titleOnly, text: methods.contains("text"), fuzzy: methods.contains("fuzzy"), semantic: methods.contains("semantic")) }
    mutating func reconcile(_ capabilities: SearchCapabilities, preferences: ClientSettings?) {
        let supportedTypes = capabilities.types.map(searchType)
        types.formIntersection(supportedTypes)
        if types.isEmpty {
            if let saved = preferences?.types {
                types = Set(supportedTypes.filter { ($0 == "Movie" && saved.movie) || ($0 == "Series" && saved.series) || ($0 == "Episode" && saved.episode) })
            }
            if types.isEmpty, let first = supportedTypes.first { types.insert(first) }
        }
        let available = capabilities.methods.filter { $0 != "title_only" }
        methods.formIntersection(available)
        if methods.isEmpty { methods = Set(available) }
        if !capabilities.methods.contains("title_only") { titleOnly = false }
        if titleOnly { methods.remove("semantic") }
        if methods.isDisjoint(with: ["text", "fuzzy"]), let engine = available.first(where: { $0 == "text" || $0 == "fuzzy" }) { methods.insert(engine) }
        if !capabilities.sources.contains(source) { source = capabilities.sources.first ?? "" }
    }
}

private struct StoredSettings: Codable {
    let version: Int
    let sourceID: String
    let libraryID: String
    let source: String
    let movie: Bool
    let series: Bool
    let episode: Bool
    let text: Bool
    let fuzzy: Bool
    let semantic: Bool
    let titleOnly: Bool
    init(_ value: ClientSettings) {
        version = 1
        sourceID = value.scope?.sourceId ?? ""; libraryID = value.scope?.libraryId ?? ""
        source = value.source
        movie = value.types?.movie ?? false; series = value.types?.series ?? false; episode = value.types?.episode ?? false
        text = value.methods?.text ?? false; fuzzy = value.methods?.fuzzy ?? false
        semantic = value.methods?.semantic ?? false; titleOnly = value.methods?.titleOnly ?? false
    }

    func validated() throws -> ClientSettings {
        guard version == 1, text || fuzzy, !titleOnly || !semantic else { throw CocoaError(.coderReadCorrupt) }
        return try normalizeSavedSettings(settings: ClientSettings(scope: SourceLibraryScope(sourceId: sourceID, libraryId: libraryID), source: source, types: SearchTypes(movie: movie, series: series, episode: episode), methods: SearchMethods(titleOnly: titleOnly, text: text, fuzzy: fuzzy, semantic: semantic)))
    }
}

struct OperationTimeout: LocalizedError {
    var errorDescription: String? { "The operation timed out. Please retry." }
    static func matches(_ error: Error) -> Bool {
        if let error = error as? ClientError, case .DeadlineExceeded = error { return true }
        return error is OperationTimeout
    }
}

private struct OperationBudget: Sendable {
    let deadline: ContinuousClock.Instant
    init(_ timeout: Duration) { deadline = ContinuousClock.now.advanced(by: timeout) }

    func check() throws {
        try Task.checkCancellation()
        guard ContinuousClock.now < deadline else { throw OperationTimeout() }
    }

    @MainActor
    func run<T: Sendable>(_ operation: @escaping @MainActor @Sendable () async throws -> T) async throws -> T {
        try Task.checkCancellation()
        guard ContinuousClock.now < deadline else { throw OperationTimeout() }
        let value = try await withThrowingTaskGroup(of: T.self) { group in
            group.addTask { try await operation() }
            group.addTask {
                try await ContinuousClock().sleep(until: deadline)
                throw OperationTimeout()
            }
            defer { group.cancelAll() }
            let value = try await group.next()!
            try Task.checkCancellation()
            guard ContinuousClock.now < deadline else { throw OperationTimeout() }
            return value
        }
        try check()
        return value
    }
}

private struct SettingsFile {
    let url: URL?
    let key: String
    let writer: (Data, URL) throws -> Void

    init(namespace: String, url: URL?, write: ((Data, URL) throws -> Void)?) throws {
        guard namespace.utf8.count <= 64 else { throw CocoaError(.fileWriteInvalidFileName) }
        key = "screenroom.settings.v1.\(namespace)"
        writer = write ?? Self.atomicWrite
        #if os(tvOS)
        self.url = url
        #else
        let name = namespace.utf8.map { String(format: "%02x", $0) }.joined()
        self.url = try url ?? FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: false)
            .appendingPathComponent("Screenroom/Settings", isDirectory: true).appendingPathComponent("settings-v1-\(name).json")
        #endif
    }

    func write(_ data: Data) throws {
        if let url { return try writer(data, url) }
        guard data.count <= 64 * 1024 else { throw CocoaError(.fileWriteOutOfSpace) }
        UserDefaults.standard.set(data, forKey: key)
        guard UserDefaults.standard.data(forKey: key) == data else { throw CocoaError(.fileWriteUnknown) }
    }

    static func atomicWrite(_ data: Data, _ url: URL) throws {
        let directory = url.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)
        try data.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }
}

enum AccountPolicy {
    static func settingsNamespace(_ namespace: String, user: String, effective: String) -> String {
        SHA256.hash(data: Data("\(namespace):\(user):\(effective)".utf8)).map { String(format: "%02x", $0) }.joined()
    }

    static func accepts(_ command: DeviceAction, device: String, session: String?) -> Bool {
        guard !device.isEmpty, device == command.target else { return false }
        if command.operation == "play" { return !command.itemId.isEmpty && command.sessionId.isEmpty }
        return ["pause", "resume", "seek", "stop"].contains(command.operation)
            && !command.sessionId.isEmpty && command.sessionId == session
    }
}

struct WatchChange {
    let item: CatalogItem
    let watched: Bool
    let plan: WatchPlan
    let scope: SourceLibraryScope
    let profile: Int
    let epoch: Int
    var needsConfirmation: Bool { item.kind == "Series" || item.kind == "Season" || plan.count > 1 }
    func setting(_ watched: Bool) -> Self {
        Self(item: item, watched: watched, plan: plan, scope: scope, profile: profile, epoch: epoch)
    }
}

@MainActor @Observable
final class CatalogStore {
    let client: Client?
    let profileClient: Client?
    let jellyfinProfile = JellyfinProfileStore()
    let artworkLoader = ArtworkLoader()
    let pageSize: UInt32
    var libraries: [MediaLibrary] = []
    var rows: [HomeRow] = []
    var items: [CatalogItem] = []
    func titles(for screen: String) -> [CatalogItem] {
        guard let kind = CatalogItem.browseKinds[screen] else { return items }
        return items.filter { $0.kind == kind }
    }

    func findTitles(for screen: String, after count: Int) async {
        guard CatalogItem.browseKinds[screen] != nil else { return }
        let current = visitGeneration
        for _ in 0..<4 {
            guard current == visitGeneration, !Task.isCancelled, loadContext?.screen == screen,
                  loadContext?.itemID == nil, error.isEmpty, pageError.isEmpty, !pageLoading,
                  !itemPage.token.isEmpty, titles(for: screen).count == count else { return }
            await loadMore()
        }
    }
    var children: [CatalogItem] = []
    var credits: [Credit] = []
    var results: [CatalogItem] = []
    var people = PeopleResults()
    var detail: CatalogItem?
    var preferences: ClientSettings?
    var capabilities: SearchCapabilities?
    var error = ""
    var loading = false
    var failedArtwork: Set<String> = []
    var artworkRevision = 0
    var searchDegradation = ""
    var effectiveSearchMethods: SearchMethods?
    var pageError = ""
    var pageLoading = false
    var itemPage = ItemPagination()
    var searchPage = ItemPagination()
    private var pageGeneration = 0
    private var searchRequest: SearchRequest?
    var persistenceWarning = ""
    var scope = SourceLibraryScope(sourceId: "", libraryId: "") {
        didSet {
            if oldValue.sourceId != scope.sourceId {
                discardNavigationEntries(clearPublished: true)
            }
        }
    }
    var navigationMemory = CatalogNavigationMemory()
    private(set) var navigationRestorationRevision = 0
    private var settingsFile: SettingsFile?
    private let operationTimeout: Duration
    private struct LoadContext: Equatable {
        let screen: String
        let scope: SourceLibraryScope
        let itemID: String?
    }
    private var loadContext: LoadContext?
    private var librarySourceID: String?
    private var generation = 0
    private var searchGeneration = 0
    private var homeProfileRevision = 0
    private var configurationError = ""
    private struct EntrySnapshot {
        let context: LoadContext?
        let rows: [HomeRow]
        let items: [CatalogItem]
        let results: [CatalogItem]
        let people: PeopleResults
        let detail: CatalogItem?
        let children: [CatalogItem]
        let credits: [Credit]
        let itemPage: ItemPagination
        let searchPage: ItemPagination
        let searchRequest: SearchRequest?
        let error: String
        let pageError: String
        let degradation: String
        let effectiveMethods: SearchMethods?
        let profileRevision: Int
        let epoch: Int
        var count: Int {
            let titles = rows.reduce(0) { $0 + $1.items.count } + items.count + results.count
            return titles + people.matches.count + children.count + credits.count + (detail == nil ? 0 : 1)
        }
    }
    private var entrySnapshots: [CatalogNavigationKey: EntrySnapshot] = [:]
    private var entryOrder: [CatalogNavigationKey] = []
    private var activeEntry: CatalogNavigationKey?
    private var activeEntryReady = false
    private var entryEpoch = 0
    private var entryProfileRevision = 0
    private var visitGeneration = 0

    func watchChange(for item: CatalogItem, watched: Bool) async throws -> WatchChange {
        guard let client else { throw CocoaError(.fileReadUnknown) }
        let requested = scope, profile = jellyfinProfile.revision, epoch = entryEpoch
        let plan = try await OperationBudget(operationTimeout).run {
            try await client.watchPlan(id: item.id, scope: requested)
        }
        guard requested == scope, profile == jellyfinProfile.revision, epoch == entryEpoch else { throw CancellationError() }
        return WatchChange(item: item, watched: watched, plan: plan, scope: requested, profile: profile, epoch: epoch)
    }

    func apply(_ change: WatchChange) async throws -> WatchResult {
        guard let client, change.scope == scope, change.profile == jellyfinProfile.revision,
              change.epoch == entryEpoch, change.plan.count > 0 else { throw CancellationError() }
        let result = try await client.setWatched(id: change.item.id, scope: change.scope,
            watched: change.watched, token: change.plan.token)
        guard change.scope == scope, change.profile == jellyfinProfile.revision,
              change.epoch == entryEpoch else { throw CancellationError() }
        return result
    }

    func nextEpisode(after item: CatalogItem) async throws -> (episode: CatalogItem, path: [CatalogItem]?)? {
        guard let client else { throw CocoaError(.fileReadUnknown) }
        let requested = scope, profile = jellyfinProfile.revision, epoch = entryEpoch
        let next = try await OperationBudget(operationTimeout).run {
            try await client.nextEpisode(id: item.id, scope: requested)
        }
        guard requested == scope, profile == jellyfinProfile.revision, epoch == entryEpoch else { throw CancellationError() }
        guard let next else { return nil }
        guard next.kind == "Episode", next.id != item.id, let season = next.parentId else { throw CocoaError(.fileReadCorruptFile) }
        let path: [CatalogItem]?
        if season == item.parent { path = nil }
        else {
            let ancestors = try await ancestors(for: season)
            guard CatalogItem(value: next).isSeasonChild(of: ancestors.last) else { throw CocoaError(.fileReadCorruptFile) }
            path = ancestors
        }
        guard requested == scope, profile == jellyfinProfile.revision, epoch == entryEpoch else { throw CancellationError() }
        return (CatalogItem(value: next), path)
    }

    struct EpisodeCreditRequest: Equatable {
        let episode: String
        let season: String
        let scope: SourceLibraryScope
        let profile: Int
        let generation: Int
        let attempt: Int
    }

    func episodeCreditRequest(for id: String, attempt: Int) -> EpisodeCreditRequest? {
        guard !loading, let detail, children.contains(where: { $0.id == id && $0.isSeasonChild(of: detail) }) else { return nil }
        return EpisodeCreditRequest(episode: id, season: detail.id, scope: scope,
            profile: jellyfinProfile.revision, generation: generation, attempt: attempt)
    }

    private func checkEpisodeCredits(_ request: EpisodeCreditRequest) throws {
        try Task.checkCancellation()
        guard request == episodeCreditRequest(for: request.episode, attempt: request.attempt) else {
            throw CancellationError()
        }
    }

    func episodeCredits(_ request: EpisodeCreditRequest) async throws -> [Credit] {
        guard let client else { throw CocoaError(.fileReadUnknown) }
        let values: [Credit] = try await collect(OperationBudget(operationTimeout)) { page in
            try self.checkEpisodeCredits(request)
            let result = try await client.listCredits(itemId: request.episode, page: page, scope: request.scope)
            return (result.credits, result.nextPageToken)
        }
        try checkEpisodeCredits(request)
        return values
    }

    func revealEpisode(_ id: String?, season: String, minimumCount: Int = 0) async {
        let current = visitGeneration
        while !Task.isCancelled, current == visitGeneration, detail?.id == season,
              children.count < minimumCount || (id != nil && !children.contains(where: { $0.id == id })),
              !pageLoading, !itemPage.token.isEmpty, pageError.isEmpty {
            await loadMore()
        }
    }

    private func discardNavigationEntries(clearPublished: Bool = false) {
        entryEpoch += 1
        visitGeneration += 1
        generation += 1
        searchGeneration += 1
        pageGeneration += 1
        entrySnapshots = [:]; entryOrder = []; activeEntry = nil; activeEntryReady = false
        navigationMemory = CatalogNavigationMemory()
        if clearPublished {
            rows = []; items = []; results = []; children = []; credits = []; detail = nil
            people = PeopleResults()
            itemPage = ItemPagination(); searchPage = ItemPagination(); searchRequest = nil
            loadContext = nil
            pageError = ""; error = ""; searchDegradation = ""; effectiveSearchMethods = nil
            loading = false; pageLoading = false
        }
    }

    private func retainActiveEntry() {
        guard activeEntryReady, let key = activeEntry,
              entryProfileRevision == jellyfinProfile.revision, key.sourceID == scope.sourceId else { return }
        let snapshot = EntrySnapshot(context: loadContext, rows: rows, items: items, results: results, people: people,
            detail: detail, children: children, credits: credits, itemPage: itemPage, searchPage: searchPage,
            searchRequest: searchRequest, error: error, pageError: pageError, degradation: searchDegradation,
            effectiveMethods: effectiveSearchMethods, profileRevision: jellyfinProfile.revision, epoch: entryEpoch)
        entrySnapshots[key] = snapshot
        entryOrder.removeAll { $0 == key }; entryOrder.append(key)
        while entryOrder.count > 16 || entrySnapshots.values.reduce(0, { $0 + $1.count }) > 10000 {
            let evicted = entryOrder.removeFirst()
            entrySnapshots.removeValue(forKey: evicted)
            navigationMemory.forget(evicted)
        }
    }

    @discardableResult
    func visit(_ key: CatalogNavigationKey, options: SearchOptions, forceBootstrap: Bool = false) async -> Bool {
        guard key.sourceID == scope.sourceId, key.source == options.source,
              key.types == options.types.sorted(), key.methods == options.methods.sorted(),
              key.titleOnly == options.titleOnly else { return false }
        let profile = jellyfinProfile.revision
        if forceBootstrap || entryProfileRevision != profile {
            discardNavigationEntries(clearPublished: entryProfileRevision != profile)
            client?.invalidateReads()
        } else {
            retainActiveEntry()
        }
        entryProfileRevision = profile
        visitGeneration += 1
        let current = visitGeneration
        let epoch = entryEpoch
        generation += 1; searchGeneration += 1; pageGeneration += 1
        pageLoading = false
        activeEntry = key
        activeEntryReady = false
        if let snapshot = entrySnapshots[key], snapshot.epoch == epoch, snapshot.profileRevision == profile {
            loadContext = snapshot.context
            scope = snapshot.context?.scope ?? SourceLibraryScope(sourceId: key.sourceID, libraryId: key.library == "all" ? "" : key.library)
            rows = snapshot.rows; items = snapshot.items; results = snapshot.results
            people = snapshot.people
            detail = snapshot.detail; children = snapshot.children; credits = snapshot.credits
            itemPage = snapshot.itemPage; searchPage = snapshot.searchPage; searchRequest = snapshot.searchRequest
            error = snapshot.error; pageError = snapshot.pageError
            searchDegradation = snapshot.degradation; effectiveSearchMethods = snapshot.effectiveMethods
            loading = false; activeEntryReady = true
            navigationRestorationRevision += 1
            return true
        }
        await load(screen: key.screen, library: key.library, itemID: key.itemID.isEmpty ? nil : key.itemID, forceBootstrap: forceBootstrap)
        if current == visitGeneration && key.itemID.isEmpty { await findTitles(for: key.screen, after: 0) }
        guard !Task.isCancelled, current == visitGeneration, epoch == entryEpoch,
              profile == jellyfinProfile.revision, key.sourceID == scope.sourceId else { return false }
        if key.screen == "Search" && key.itemID.isEmpty && error.isEmpty {
            await search(query: key.query, library: key.library, options: options, mode: key.mode, personID: key.personID)
        }
        guard !Task.isCancelled, current == visitGeneration, epoch == entryEpoch,
              profile == jellyfinProfile.revision, key.sourceID == scope.sourceId else { return false }
        activeEntryReady = true
        return true
    }

    private static func validateEndpoint(_ endpoint: String) throws {
        guard let url = URLComponents(string: endpoint), let host = url.host,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
              url.path.isEmpty || url.path == "/" else {
            throw NSError(domain: "ScreenroomConfiguration", code: 1, userInfo: [NSLocalizedDescriptionKey: "Invalid API endpoint configuration."])
        }
        if url.scheme == "https" { return }
        #if DEBUG
        if url.scheme == "http", ["127.0.0.1", "localhost", "::1", "[::1]"].contains(host.lowercased()) { return }
        #endif
        throw NSError(domain: "ScreenroomConfiguration", code: 2, userInfo: [NSLocalizedDescriptionKey: "API endpoint requires HTTPS; debug builds allow HTTP only on loopback."])
    }

    init(settingsURL: URL? = nil, settingsWriter: ((Data, URL) throws -> Void)? = nil,
         account: (user: String, token: String, effective: String)? = nil, signInOnly: Bool = false) {
        operationTimeout = .seconds(120)
        let env = ProcessInfo.processInfo.environment
        let args = ProcessInfo.processInfo.arguments
        pageSize = min(100, max(1, UInt32(env["SCREENROOM_API_PAGE_SIZE"] ?? "100") ?? 100))
        func config(_ name: String, _ fallback: String) -> String {
            if let index = args.firstIndex(of: "--\(name)"), args.indices.contains(index + 1) { return args[index + 1] }
            return env[name] ?? fallback
        }
        do {
            let previewEndpoint = "https://preview-screenroom.holdenitdown.net"
            let endpoint = config("SCREENROOM_API_ENDPOINT", previewEndpoint)
            try Self.validateEndpoint(endpoint)
            var context = ClientConfig(endpoint: endpoint, userId: "", timeoutMs: 15000)
            let reads = try Client(config: context)
            // Core mutation settlement invalidates reads on its owning client.
            context.timeoutMs = 5000
            let profiles = try Client(config: context)
            if let account {
                let signedReads = try reads.withSession(userId: account.user, token: account.token)
                let signedProfiles = try profiles.withSession(userId: account.user, token: account.token)
                client = signedReads
                profileClient = signedProfiles
            } else {
                client = reads
                profileClient = profiles
            }
        } catch { client = nil; profileClient = nil; configurationError = "Screenroom couldn’t connect. Check the app’s server configuration."; self.error = configurationError }
        preferences = defaultSettings()
        if signInOnly { return }
        let base = config("SCREENROOM_E2E_SETTINGS_NAMESPACE", "default")
        let namespace = account.map { AccountPolicy.settingsNamespace(base, user: $0.user, effective: $0.effective) } ?? base
        do {
            let file = try SettingsFile(namespace: namespace, url: settingsURL, write: settingsWriter)
            settingsFile = file
            if let url = file.url, FileManager.default.fileExists(atPath: url.path) {
                preferences = try JSONDecoder().decode(StoredSettings.self, from: Data(contentsOf: url)).validated()
            } else if let legacy = UserDefaults.standard.data(forKey: file.key) {
                preferences = try JSONDecoder().decode(StoredSettings.self, from: legacy).validated()
                if file.url != nil { try file.write(try JSONEncoder().encode(StoredSettings(preferences!))) }
            }
        } catch { persistenceWarning = "Couldn’t restore your saved settings." }
        scope = preferences?.scope ?? SourceLibraryScope(sourceId: "", libraryId: "")
    }

    init(client: Client, profileClient: Client? = nil, pageSize: UInt32 = 100, operationTimeout: Duration = .seconds(120), settingsURL: URL? = nil, settingsWriter: ((Data, URL) throws -> Void)? = nil) {
        precondition(profileClient == nil || profileClient !== client)
        self.client = client
        self.profileClient = profileClient
        self.pageSize = pageSize
        self.operationTimeout = operationTimeout
        preferences = defaultSettings()
        if let settingsURL {
            do {
                settingsFile = try SettingsFile(namespace: ProcessInfo.processInfo.environment["SCREENROOM_E2E_SETTINGS_NAMESPACE"] ?? "default", url: settingsURL, write: settingsWriter)
            } catch { persistenceWarning = "Couldn’t restore your saved settings." }
        }
    }

    func libraryTitle(_ id: String) -> String { id == "all" || id.isEmpty ? "All libraries" : libraries.first { $0.id == id }?.title ?? "Library" }

    private func collect<T: Sendable>(_ budget: OperationBudget, _ fetch: @escaping @MainActor @Sendable (Page) async throws -> ([T], String)) async throws -> [T] {
        var values: [T] = []; var token = ""; var seen: Set<String> = []
        for _ in 0..<512 {
            try Task.checkCancellation()
            let page = Page(size: pageSize, token: token)
            let (batch, next) = try await budget.run { try await fetch(page) }
            try Task.checkCancellation()
            guard values.count + batch.count <= 10000 else { throw CocoaError(.fileReadTooLarge) }
            values += batch
            if next.isEmpty { return values }
            guard seen.insert(next).inserted else { throw CocoaError(.fileReadCorruptFile) }
            token = next
        }
        throw CocoaError(.fileReadTooLarge)
    }

    func invalidate() {
        discardNavigationEntries()
        client?.invalidateReads()
        artworkRevision += 1
        failedArtwork = []
    }

    func load(screen: String, library: String, itemID: String?, forceBootstrap: Bool = false) async {
        let budget = OperationBudget(operationTimeout)
        let profileRevision = jellyfinProfile.revision
        generation += 1
        searchGeneration += 1
        pageGeneration += 1
        pageLoading = false; pageError = ""; itemPage = ItemPagination(); searchPage = ItemPagination(); searchRequest = nil
        let current = generation
        let requestedScope = SourceLibraryScope(sourceId: scope.sourceId, libraryId: library == "all" ? "" : library)
        let context = LoadContext(screen: screen, scope: requestedScope, itemID: itemID)
        if context != loadContext {
            rows = []; items = []; results = []
            detail = nil; credits = []; children = []
            searchDegradation = ""; effectiveSearchMethods = nil
        }
        if let source = librarySourceID, source != requestedScope.sourceId { libraries = []; capabilities = nil }
        librarySourceID = requestedScope.sourceId
        loadContext = context
        people = PeopleResults()
        loading = true; error = ""
        scope = requestedScope
        guard let client else { error = configurationError; loading = false; return }
        do {
            if (libraries.isEmpty && capabilities == nil) || forceBootstrap {
                let values = try await collect(budget) { page in
                    let result = try await client.listLibraries(sourceId: requestedScope.sourceId, page: page)
                    return (result.libraries, result.nextPageToken)
                }
                try Task.checkCancellation()
                let caps = try await budget.run { try await client.getSearchCapabilities() }
                try budget.check()
                guard current == generation, profileRevision == jellyfinProfile.revision else { return }
                libraries = values; capabilities = caps
            }
            try budget.check()
            guard current == generation, profileRevision == jellyfinProfile.revision else { return }
            if let itemID {
                let item = try await budget.run { try await client.getItem(id: itemID, scope: requestedScope) }
                try Task.checkCancellation()
                async let people = collect(budget) { page in
                    let result = try await client.listCredits(itemId: itemID, page: page, scope: requestedScope)
                    return (result.credits, result.nextPageToken)
                }
                let descendants = try await budget.run { try await client.listChildren(parentId: itemID, page: Page(size: self.pageSize, token: ""), scope: requestedScope) }
                let loadedCredits = try await people
                try budget.check()
                guard current == generation, profileRevision == jellyfinProfile.revision else { return }
                let mapped = try itemPage.append(descendants.items, next: descendants.nextPageToken, to: [])
                var title = item
                if title.progressPercent == nil, let key = activeEntry,
                   key.screen == "Home", key.itemID == itemID {
                    let home = CatalogNavigationKey(screen: key.screen, library: key.library, itemID: "", query: "",
                        source: key.source, types: key.types, methods: key.methods, titleOnly: key.titleOnly, sourceID: key.sourceID)
                    if let snapshot = entrySnapshots[home], snapshot.profileRevision == profileRevision,
                       snapshot.context?.scope == requestedScope {
                        let row = snapshot.rows.first { $0.id == "continue-watching" }
                        title.progressPercent = row?.items.first { $0.id == itemID }?.progressPercent
                    }
                }
                let result = CatalogItem(value: title)
                detail = result; credits = loadedCredits
                children = descendants.nextPageToken.isEmpty ? result.orderedChildren(mapped) : mapped
            } else if screen == "Home" {
                let profileRevision = jellyfinProfile.revision
                if homeProfileRevision != profileRevision { client.invalidateReads() }
                let values = try await budget.run { try await client.getHome(scope: requestedScope) }
                try budget.check()
                guard current == generation, profileRevision == jellyfinProfile.revision else { return }
                rows = values
                homeProfileRevision = profileRevision
            } else if screen == "Library" || CatalogItem.browseKinds[screen] != nil {
                let values = try await budget.run { try await client.listLibraryItems(scope: requestedScope, page: Page(size: self.pageSize, token: "")) }
                try budget.check()
                guard current == generation, profileRevision == jellyfinProfile.revision else { return }
                items = try itemPage.append(values.items, next: values.nextPageToken, to: [])
            }
        } catch {
            if !Task.isCancelled && current == generation && profileRevision == jellyfinProfile.revision {
                let subject: String
                if itemID != nil { subject = "title details" }
                else if screen == "Home" { subject = "Home" }
                else if screen == "Library" { subject = libraryTitle(library) }
                else { subject = "libraries" }
                self.error = OperationTimeout.matches(error) ? "The request for \(subject) timed out." : "Couldn’t load \(subject)."
            }
        }
        if current == generation { loading = false }
    }

    func search(query: String, library: String, options: SearchOptions, mode: SearchMode = .titles, personID: String = "") async {
        let budget = OperationBudget(operationTimeout)
        let profileRevision = jellyfinProfile.revision
        searchGeneration += 1
        pageGeneration += 1
        pageLoading = false; pageError = ""; searchPage = ItemPagination(); searchRequest = nil
        let current = searchGeneration
        results = []
        people = PeopleResults()
        searchDegradation = ""; effectiveSearchMethods = nil
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !term.isEmpty || !personID.isEmpty, let client else { return }
        let requestedScope = SourceLibraryScope(sourceId: scope.sourceId, libraryId: library == "all" ? "" : library)
        let page = Page(size: pageSize, token: "")
        do {
            if !term.isEmpty { try await budget.run { try await Task.sleep(for: .milliseconds(350)) } }
            if !personID.isEmpty {
                let values = try await budget.run {
                    try await client.listPersonTitles(personId: personID, query: term, page: page, scope: requestedScope)
                }
                try budget.check()
                guard current == searchGeneration, profileRevision == jellyfinProfile.revision else { return }
                results = try searchPage.append(values.items, next: values.nextPageToken, to: [])
                return
            }
            if mode != .titles {
                do {
                    let values = try await budget.run {
                        try await client.searchPeople(query: term, page: page, scope: requestedScope)
                    }
                    try budget.check()
                    guard current == searchGeneration, profileRevision == jellyfinProfile.revision else { return }
                    try people.append(values)
                } catch {
                    guard !Task.isCancelled, current == searchGeneration, profileRevision == jellyfinProfile.revision else { return }
                    people.error = "Couldn’t search people."
                }
                if mode == .people { return }
            }
            let request = SearchRequest(query: query, libraryId: requestedScope.libraryId, types: options.coreTypes, methods: options.coreMethods, source: options.source, page: Page(size: pageSize, token: ""), sourceId: requestedScope.sourceId)
            let values = try await budget.run { try await client.search(request: request) }
            try budget.check()
            guard current == searchGeneration, profileRevision == jellyfinProfile.revision else { return }
            results = try searchPage.append(values.items, next: values.nextPageToken, to: [])
            searchRequest = request; searchDegradation = values.degradationReason; effectiveSearchMethods = values.effectiveMethods; error = ""
        } catch {
            if !Task.isCancelled && current == searchGeneration && profileRevision == jellyfinProfile.revision { self.error = "Couldn’t search \(libraryTitle(library))." }
        }
    }

    func loadMorePeople() async {
        guard !pageLoading, let client, let key = activeEntry, key.screen == "Search", key.itemID.isEmpty,
              key.mode != .titles, key.personID.isEmpty, !people.page.token.isEmpty else { return }
        let profile = jellyfinProfile.revision
        let current = pageGeneration
        let requestedScope = scope
        let page = Page(size: pageSize, token: people.page.token)
        let budget = OperationBudget(operationTimeout)
        pageLoading = true
        people.error = ""
        defer { if current == pageGeneration { pageLoading = false } }
        do {
            let values = try await budget.run {
                try await client.searchPeople(query: key.query.trimmingCharacters(in: .whitespacesAndNewlines),
                                              page: page, scope: requestedScope)
            }
            try budget.check()
            guard current == pageGeneration, profile == jellyfinProfile.revision else { return }
            try people.append(values)
        } catch {
            if !Task.isCancelled && current == pageGeneration && profile == jellyfinProfile.revision {
                people.error = "Couldn’t load more people."
            }
        }
    }

    func loadMore(search: Bool = false) async {
        let profileRevision = jellyfinProfile.revision
        guard !pageLoading, let client, !(search ? searchPage.token : itemPage.token).isEmpty else { return }
        let current = pageGeneration
        let context = loadContext
        let requestedScope = scope
        let token = search ? searchPage.token : itemPage.token
        pageLoading = true; pageError = ""
        let budget = OperationBudget(operationTimeout)
        do {
            if search, let key = activeEntry, !key.personID.isEmpty {
                let page = Page(size: pageSize, token: token)
                let values = try await budget.run {
                    try await client.listPersonTitles(personId: key.personID,
                        query: key.query.trimmingCharacters(in: .whitespacesAndNewlines), page: page, scope: requestedScope)
                }
                try budget.check()
                guard current == pageGeneration, profileRevision == jellyfinProfile.revision else { return }
                results = try searchPage.append(values.items, next: values.nextPageToken, to: results)
            } else if search, var request = searchRequest {
                request.page = Page(size: pageSize, token: token)
                let sent = request
                let page = try await budget.run { try await client.search(request: sent) }
                try budget.check()
                guard current == pageGeneration, profileRevision == jellyfinProfile.revision else { return }
                results = try searchPage.append(page.items, next: page.nextPageToken, to: results)
                if !page.degradationReason.isEmpty { searchDegradation = page.degradationReason }
                effectiveSearchMethods = page.effectiveMethods
            } else if let context {
                let page = try await budget.run {
                    if let id = context.itemID { return try await client.listChildren(parentId: id, page: Page(size: self.pageSize, token: token), scope: requestedScope) }
                    return try await client.listLibraryItems(scope: requestedScope, page: Page(size: self.pageSize, token: token))
                }
                try budget.check()
                guard current == pageGeneration, profileRevision == jellyfinProfile.revision else { return }
                if context.itemID != nil {
                    children = try itemPage.append(page.items, next: page.nextPageToken, to: children)
                    if page.nextPageToken.isEmpty, let detail { children = detail.orderedChildren(children) }
                }
                else { items = try itemPage.append(page.items, next: page.nextPageToken, to: items) }
            }
        } catch {
            if !Task.isCancelled && current == pageGeneration && profileRevision == jellyfinProfile.revision {
                pageError = OperationTimeout.matches(error) ? "Loading the next page timed out." :
                    (search ? "Couldn’t load more results." : "Couldn’t load the next page.")
            }
        }
        if current == pageGeneration { pageLoading = false }
    }

    func retryHomeRows() async {
        guard let client else { return }
        let profileRevision = jellyfinProfile.revision
        let current = generation
        let requestedScope = scope
        client.invalidateReads()
        do {
            let values = try await OperationBudget(operationTimeout).run { try await client.getHome(scope: requestedScope) }
            guard current == generation, profileRevision == jellyfinProfile.revision, !Task.isCancelled else { return }
            rows = values
        } catch {
            // Keep existing rows, including their sanitized retry state.
        }
    }

    func save(options: SearchOptions, library: String) {
        let value = ClientSettings(scope: SourceLibraryScope(sourceId: scope.sourceId, libraryId: library == "all" ? "" : library), source: options.source, types: options.coreTypes, methods: options.coreMethods)
        do {
            let saved = try validateSettings(settings: value)
            preferences = saved
            retrySettingsSave()
        } catch { persistenceWarning = "Couldn’t save your settings." }
    }

    func retrySettingsSave() {
        do {
            guard let file = settingsFile, let preferences else { throw CocoaError(.fileWriteUnknown) }
            try file.write(try JSONEncoder().encode(StoredSettings(preferences)))
            persistenceWarning = ""
        } catch { persistenceWarning = "Couldn’t save your settings. Your choices still apply until you close Screenroom." }
    }

    func ancestors(for id: String, in requested: SourceLibraryScope? = nil) async throws -> [CatalogItem] {
        let budget = OperationBudget(operationTimeout)
        guard let client else { throw CocoaError(.fileReadUnknown) }
        let requestedScope = requested ?? scope
        var value = try await budget.run { try await client.getItem(id: id, scope: requestedScope) }
        var values = [CatalogItem(value: value)]
        var seen: Set<String> = [value.id]
        while let parent = value.parentId {
            guard seen.count < 512, seen.insert(parent).inserted else { throw CocoaError(.fileReadCorruptFile) }
            value = try await budget.run { try await client.getItem(id: parent, scope: requestedScope) }
            values.insert(CatalogItem(value: value), at: 0)
        }
        try Task.checkCancellation()
        guard ContinuousClock.now < budget.deadline else { throw OperationTimeout() }
        return values
    }
}

package org.screenroom.ui

import android.graphics.BitmapFactory
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import org.screenroom.core.*

internal typealias Art = Artwork
internal typealias Person = Credit
internal enum class SearchMode { All, Titles, People }
internal data class SearchState(
    val query: String = "", val methods: Methods = Methods(), val settings: Boolean = false,
    val source: String = "", val types: Set<String> = emptySet(),
    val mode: SearchMode = SearchMode.All, val person: Person? = null,
) {
    val wantsPeople get() = person == null && mode != SearchMode.Titles && query.isNotBlank()
    val wantsTitles get() = person != null || mode != SearchMode.People && query.isNotBlank()
    fun filterBy(person: Person?) = copy(query = "", settings = false, mode = SearchMode.All, person = person)
}
internal data class HomeSection(val title: String, val items: List<Title>, val error: String?, val id: String)
internal data class TitleDetail(val item: Title, val ancestors: List<Title>)
internal typealias Rights = org.screenroom.core.Rights
internal data class Title(val record: Item, val cast: List<Person> = emptyList(), val crew: List<Person> = emptyList()) {
    val id get() = record.id
    val title get() = record.title
    val kind get() = record.kind.replaceFirstChar { it.uppercase() }
    val year get() = record.year
    val meta get() = record.subtitle
    val rights get() = record.titleRights
    val overview get() = record.overview
    val parent get() = record.parentId
    val progress get() = record.progressPercent?.toInt()
    val watched get() = record.watched
    val playbackAccessibility get() = listOfNotNull(record.watched?.let { if (it) "Watched" else "Unwatched" }, progress?.let { "Playback progress $it%" }).joinToString(", ")
    fun labels(seasonContext: Boolean = false) = cardLabels(kind, title, meta, year, seasonContext)
    fun accessibility(seasonContext: Boolean = false) = if (kind != "Episode") listOf(title, kind, meta, playbackAccessibility).filter(String::isNotEmpty).joinToString(", ")
        else labels(seasonContext).let { listOf(it.heading, it.subtitle, playbackAccessibility).filter(String::isNotEmpty).joinToString(", ") }
    val cardAccessibility get() = accessibility()
    val date get() = record.releaseDate
    val runtime: String? get() = record.runtime?.let { time ->
        time.display.takeIf(String::isNotBlank) ?: time.seconds?.takeIf { it > 0u }?.let {
            val minutes = ((it.toLong() + 30) / 60).coerceAtLeast(1)
            listOfNotNull("${minutes / 60}h".takeIf { minutes >= 60 }, "${minutes % 60}m".takeIf { minutes % 60 != 0L }).joinToString(" ")
        }
    }
    val artwork get() = record.artwork
}
internal data class Methods(val text: Boolean = true, val fuzzy: Boolean = true, val semantic: Boolean = true, val titleOnly: Boolean = false)
internal fun Item.ui() = Title(this)
internal fun List<MediaLibrary>.resolveLibrary(selection: String) = firstOrNull { it.id == selection } ?: firstOrNull()
internal fun SearchCapabilities.defaultMethods() = Methods("text" in methods, "fuzzy" in methods, "semantic" in methods, false)
internal fun SearchCapabilities.canUseTitleOnly() = "title_only" in methods && ("text" in methods || "fuzzy" in methods)
internal fun SearchCapabilities.toggleTitleOnly(current: Methods): Methods {
    if (current.titleOnly) return current.copy(titleOnly = false)
    if (!canUseTitleOnly()) return current
    val text = "text" in methods && (current.text || !current.fuzzy)
    val fuzzy = "fuzzy" in methods && (current.fuzzy || !text)
    return Methods(text, fuzzy, false, true)
}
internal fun SearchCapabilities.allowedTypes(types: SearchTypes?) = this.types.filter { when (it) { "Movie" -> types?.movie == true; "Series" -> types?.series == true; "Episode" -> types?.episode == true; else -> false } }.toSet()
internal fun SearchCapabilities.allowedSource(source: String) = sources.firstOrNull { it == source } ?: sources.firstOrNull().orEmpty()
internal fun sourceLabel(source: String) = if (source == "all") "All" else source.replaceFirstChar { it.uppercase() }
internal fun validLink(url: String): Boolean = try { java.net.URI(url).let { it.scheme in setOf("http", "https") && !it.host.isNullOrBlank() && it.userInfo == null && it.port in -1..65535 && url.none(Char::isISOControl) } } catch (_: Exception) { false }
internal fun providerStatus(status: String): String? = when (status.lowercase()) {
    "available" -> "Listing available"
    "unavailable" -> "Listing unavailable"
    "unverified" -> "Listing unverified"
    else -> null
}
internal data class ProviderPresentation(val label: String, val url: String?)
internal fun ProviderReference.presentation(rating: Rating?, score: String): ProviderPresentation = ProviderPresentation(
    if (rating?.provider?.equals(provider, ignoreCase = true) == true) "$provider · $score" else provider,
    url.takeIf { validLink(it) && when (provider.lowercase()) {
        "imdb" -> it.matches(Regex("https://(www\\.)?imdb\\.com/title/tt[0-9]+/?"))
        "tmdb" -> it.matches(Regex("https://(www\\.)?themoviedb\\.org/(movie|tv)/[0-9]+/?"))
        else -> true
    } })

internal class CoreStore(endpoint: String, private val userId: String, private val settingsStore: SettingsStore, private val token: String) {
    private val config = ClientConfig(endpoint, "", 3000u)
    private fun scoped(config: ClientConfig): Client {
        require(userId.isNotBlank() && token.isNotBlank())
        val base = Client(config)
        return try { base.withSession(userId, token) } finally { base.close() }
    }
    val client = scoped(config.copy(timeoutMs = 15_000u))
    fun profileClient() = scoped(config)
    var pendingProfileSource by mutableStateOf<String?>(null)
    var homeRows by mutableStateOf(emptyList<HomeSection>())
    val artworkRequests = ArtworkRequests { url: String ->
        val bytes = coreRequest { client.loadArtwork(url) }
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) {
            // A single decoded full-size poster can occupy more than 20 MB.
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true; inSampleSize = 1 }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
            options.inJustDecodeBounds = false
            val longest = maxOf(options.outWidth, options.outHeight)
            while (longest / options.inSampleSize > 1152) options.inSampleSize *= 2
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap() ?: error("Artwork unavailable")
        }
    }
    var homeScope by mutableStateOf<SourceLibraryScope?>(null)
    val localSettings = settingsStore.session
    val preferences get() = localSettings.value
    var capabilities by mutableStateOf<SearchCapabilities?>(null)
    var libraries by mutableStateOf(emptyList<MediaLibrary>())
    var saving by mutableStateOf(false)
    private val preferenceLock = Mutex()
    val readRefresh = ReadRefresh()
    private val bootstrapRequests = RequestGeneration()
    private val profileRequests = RequestGeneration()
    fun refreshReads() { client.invalidateReads(); readRefresh.advance() }
    fun clearProfileReads() {
        bootstrapRequests.next()
        profileRequests.next()
        homeScope = null
        homeRows = emptyList()
        refreshReads()
    }
    fun libraryId(selection: String) = selection.takeUnless { it == "all" }.orEmpty()
    fun requestScope(selection: String) = SourceLibraryScope(preferences.scope?.sourceId.orEmpty(), libraryId(selection))
    fun libraryTitle(selection: String) = libraries.resolveLibrary(selection)?.title.orEmpty()
    suspend fun bootstrap(scope: SourceLibraryScope) = readOperation { coroutineScope {
        val request = bootstrapRequests.next()
        val capabilitiesRead = async { coreRequest { client.getSearchCapabilities() } }
        val (_, libraries) = readTogether(
            primary = {
                coreRequest { client.getHome(scope) }.map {
                    HomeSection(it.title, it.items.map(Item::ui), it.readError?.let { error -> progressError(error.code) }, it.id)
                }
            },
            secondary = {
                collectPages { token -> coreRequest { client.listLibraries(scope.sourceId, org.screenroom.core.Page(100u, token)) }
                    .let { it.libraries to it.nextPageToken } }
            },
            onPrimary = { rows ->
                if (!bootstrapRequests.current(request)) throw kotlinx.coroutines.CancellationException("Superseded bootstrap")
                homeRows = rows
                homeScope = scope
            }
        )
        val caps = capabilitiesRead.await().let { it.copy(types = it.types.map { type -> type.replaceFirstChar(Char::uppercase) }) }
        currentCoroutineContext().ensureActive()
        if (!bootstrapRequests.current(request)) throw kotlinx.coroutines.CancellationException("Superseded bootstrap")
        val source = caps.allowedSource(preferences.source)
        if (source.isNotEmpty() && source != preferences.source) update(source = source)
        currentCoroutineContext().ensureActive()
        if (!bootstrapRequests.current(request)) throw kotlinx.coroutines.CancellationException("Superseded bootstrap")
        capabilities = caps
        this@CoreStore.libraries = listOf(MediaLibrary("all", "All libraries")) + libraries
    } }
    suspend fun detail(id: String, library: String, parents: Boolean = true): TitleDetail = readOperation { coroutineScope {
        val request = profileRequests.capture()
        val scope = requestScope(library)
        val (detail, credits) = readTogether(
            primary = {
                val item = coreRequest { client.getItem(id, scope) }.ui()
                val chain = if (parents) loadParentChain(item, { it.id }, { it.parent }) {
                    coreRequest { client.getItem(it, scope) }.ui()
                } else emptyList()
                TitleDetail(item, chain)
            },
            secondary = {
                collectPages { token ->
                    val result = coreRequest { client.listCredits(id, org.screenroom.core.Page(100u, token), scope) }
                    result.credits to result.nextPageToken
                }
            }
        )
        val (cast, crew) = credits.partition { it.department.equals("cast", true) }
        currentCoroutineContext().ensureActive()
        if (!profileRequests.current(request)) throw kotlinx.coroutines.CancellationException("Superseded detail")
        detail.copy(item = detail.item.copy(cast = cast, crew = crew))
    } }
    suspend fun update(types: Set<String>? = null, methods: Methods? = null, source: String? = null, library: String? = null) = preferenceLock.withLock {
        saving = true
        try {
        val current = preferences
        val next = current.copy(types = types?.let { SearchTypes("Movie" in it, "Series" in it, "Episode" in it) } ?: current.types,
            methods = methods?.let { SearchMethods(it.titleOnly, it.text, it.fuzzy, it.semantic) } ?: current.methods,
            source = source ?: current.source,
            scope = library?.let { requestScope(it) } ?: current.scope)
        localSettings.update(next)
        } finally { saving = false }
    }
    suspend fun retrySettings() = preferenceLock.withLock {
        saving = true
        try { localSettings.retry() } finally { saving = false }
    }
}
internal val LocalCore = staticCompositionLocalOf<CoreStore> { error("Core not provided") }

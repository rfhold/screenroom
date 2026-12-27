@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package org.screenroom.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onLayoutRectChanged
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.foundation.focusGroup
import androidx.compose.ui.input.key.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import org.screenroom.core.SearchRequest
import org.screenroom.core.SearchTypes
import org.screenroom.core.SearchMethods
import org.screenroom.core.PlaybackStartPolicy

private data class Page(val screen: String = "home", val library: String = "", val id: String? = null,
    val search: SearchState = SearchState(), val entry: String = java.util.UUID.randomUUID().toString(), val episode: String? = null)
private class FocusReturn(
    target: String?, val record: (String) -> Unit, val menuOpen: () -> Boolean, val sidebar: FocusRequester,
) {
    var target by mutableStateOf(target)
    var last: FocusRequester? = null
    var focusQuery by mutableStateOf(false)
}
private val LocalFocusReturn = compositionLocalOf<FocusReturn?> { null }
private class EntryRead(val entry: String, val epoch: Int, val pages: EntryPages<Title>, val people: EntryPages<Person>)
private val LocalEntryRead = staticCompositionLocalOf<EntryRead> { error("Missing navigation read owner") }

@Composable
internal fun Modifier.returnableFocus(identity: String, enabled: Boolean = true, initial: Boolean = false): Modifier {
    val restoration = LocalFocusReturn.current ?: return this
    val requester = remember { FocusRequester() }
    val keyboard = keyboardNavigation()
    DisposableEffect(restoration, requester) {
        onDispose { if (restoration.last === requester) restoration.last = null }
    }
    LaunchedEffect(identity, enabled, restoration.target == identity) {
        if (keyboard && enabled && !restoration.menuOpen() && (restoration.target == identity ||
            initial && restoration.target == null && restoration.last == null)) requester.requestFocus()
    }
    return focusRequester(requester).onFocusChanged {
        if (it.isFocused) {
            restoration.last = requester
            restoration.target = null
            restoration.record(identity)
        }
    }
}

private class NearestVisibleFocus(val margin: Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float = when {
        size + 2 * margin >= containerSize -> offset
        offset < margin -> offset - margin
        offset + size > containerSize - margin -> offset + size - containerSize + margin
        else -> 0f
    }
}

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun HomeScreen(television: Boolean = false, endpoint: String = DEFAULT_API_ENDPOINT, userId: String? = null, settingsNamespace: String = "default", debug: Boolean = false, settings: SettingsStore? = null, registerBack: (() -> Boolean) -> Unit = {}) {
    val configurationError = remember(endpoint, debug) { endpointError(endpoint, debug) }
    if (configurationError != null) {
        Column(Modifier.fillMaxSize().background(LocalScreenroomColors.current.background).padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Heading("Invalid server address")
            StatusLabel("Screenroom needs a valid server address to open the catalog.", muted = false)
        }
        return
    }
    val context = androidx.compose.ui.platform.LocalContext.current
    val settingsStore = remember(context, settingsNamespace, settings) { settings ?: SettingsStore(context, settingsNamespace) }
    val store = remember(endpoint, userId, settingsStore) { CoreStore(endpoint, userSelector(endpoint, userId), settingsStore) }
    DisposableEffect(store) { onDispose { store.artworkRequests.close(); store.client.cancelAll(); store.client.close() } }
    key(store) { CompositionLocalProvider(LocalCore provides store, LocalTelevision provides television) { CoreHomeScreen(television, registerBack) } }
}

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun CoreHomeScreen(television: Boolean, registerBack: (() -> Boolean) -> Unit) {
    val store = LocalCore.current
    val scope = rememberCoroutineScope()
    val context = androidx.compose.ui.platform.LocalContext.current
    var playback by remember { mutableStateOf<NativePlayback?>(null) }
    val recovery = remember { ProfileRecovery<NativePlayback>() }
    var playbackOwner by remember { mutableLongStateOf(recovery.capture()) }
    val presentation = remember { PlaybackPresentation() }
    var playingItem by remember { mutableStateOf<Title?>(null) }
    val views = rememberSaveableStateHolder()
    val focusedControls = remember { mutableMapOf<String, String>() }
    val scrollPositions = remember { mutableMapOf<String, Int>() }
    val entryPages = remember { EntryPages<Title>(id = { it.id }) }
    val peoplePages = remember { EntryPages<Person>(id = { it.id }) }
    val readEpoch by store.readRefresh.generation.collectAsState()
    DisposableEffect(store) { onDispose { playback?.stop("client_changed") } }
    fun play(item: Title, library: String, startPolicy: PlaybackStartPolicy) {
        if (playback != null || recovery.visible?.cleanupOpen == true) return
        playbackOwner = recovery.capture()
        presentation.fullscreen = false
        playingItem = item
        playback = NativePlayback(context, store.profileClient(), item.id, store.requestScope(library), startPolicy)
    }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var status by rememberSaveable { mutableStateOf("") }
    var page by remember { mutableStateOf(Page(library = store.preferences.scope?.libraryId.orEmpty())) }
    var homeScope by remember { mutableStateOf(store.requestScope(page.library)) }
    LaunchedEffect(reload, homeScope) {
        val reportRefresh = status == "Refreshing catalog…"
        loading = store.homeScope != homeScope; error = null
        try { store.bootstrap(homeScope); if (reportRefresh && status.isNotEmpty()) status = "Catalog refreshed." }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { error = "Could not load the catalog."; if (reportRefresh && status.isNotEmpty()) status = error!! }
        finally { loading = false }
    }
    val history = remember { NavigationHistory<Page>() }
    var expanded by rememberSaveable { mutableStateOf(false) }
    val preferredTypes = store.capabilities?.allowedTypes(store.preferences.types).orEmpty()
    val needsCatalog = page.screen == "home" || page.screen != "profile" && store.capabilities == null
    val loadingHome = loading && needsCatalog
    val refresh: () -> Unit = { store.refreshReads(); reload++ }
    val recovering = recovery.visible
    LaunchedEffect(recovering) {
        if (recovering != null && recovering.cleanupOpen) {
            snapshotFlow { recovering.stopOutcome }.first {
                it == StopOutcome.CONFIRMED || it == StopOutcome.RECOVERY_EXPIRED
            }
            if (recovery.visible === recovering && recovering.stopOutcome == StopOutcome.CONFIRMED) refresh()
        }
    }
    val refreshCatalog: () -> Unit = { status = "Refreshing catalog…"; refresh() }
    val profile = recovery.capture()
    val details = remember(profile) { mutableStateMapOf<String, TitleDetail>() }
    val detail = details[page.entry]?.takeIf { it.item.id == page.id }
    val episodes = remember(profile, page.entry, page.id) { EpisodeListState() }
    val watch = remember(profile, page.entry, page.id) { WatchAction() }
    var detailError by remember(page.entry, readEpoch) { mutableStateOf(false) }
    val detailRequests = remember { RequestGeneration() }
    LaunchedEffect(page.entry, page.id, readEpoch) {
        val request = detailRequests.next()
        val current = page
        detailError = false
        if (current.screen == "detail" && current.id != null) {
            try {
                val response = store.detail(current.id, current.library)
                if (detailRequests.current(request) && page.entry == current.entry && page.id == current.id && recovery.current(profile)) {
                    val parent = response.ancestors.firstOrNull()
                    if (response.item.kind == "Episode" && parent?.kind == "Season") {
                        details[current.entry] = TitleDetail(parent, response.ancestors.drop(1))
                        page = current.copy(id = parent.id, episode = response.item.id)
                    } else details[current.entry] = response
                }
            }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { if (detailRequests.current(request)) detailError = true }
        }
    }
    val contentFocus = remember { FocusRequester() }
    val sidebarFocus = remember { FocusRequester() }
    val focus = remember(page.entry, playback) {
        val entry = page.entry
        FocusReturn(focusedControls[entry], { focusedControls[entry] = it }, { expanded }, sidebarFocus)
    }
    fun leaveMenu() {
        expanded = false
        if (television && focus.last?.requestFocus() != true) contentFocus.requestFocus()
    }
    var settingsError by rememberSaveable { mutableStateOf(false) }
    fun persist(change: suspend () -> Unit) { scope.launch {
        try { change(); settingsError = false }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { settingsError = true }
    } }
    fun changePage(next: Page) {
        if (page.screen == "profile" && store.homeScope == null) reload++
        page = next
        expanded = false
        status = ""
        persist { store.update(library = next.library) }
        if (next.screen == "home") homeScope = store.requestScope(next.library)
    }
    fun forget(entry: Page) {
        views.removeState(entry.entry)
        focusedControls.remove(entry.entry)
        scrollPositions.remove(entry.entry)
        entryPages.remove(entry.entry)
        peoplePages.remove(entry.entry)
        details.remove(entry.entry)
    }
    fun navigate(next: Page) { history.push(page)?.let(::forget); changePage(next) }
    fun openSearch(person: Person? = null) {
        val defaults = SearchState(types = preferredTypes, source = store.preferences.source,
            methods = store.preferences.methods?.let { Methods(it.text, it.fuzzy, it.semantic, it.titleOnly) } ?: Methods())
        val search = if (page.screen == "search") page.search else defaults
        navigate(Page("search", page.library, search = search.filterBy(person)))
    }
    fun returnToPrevious() { val departed = page; changePage(history.pop()); forget(departed) }
    fun selectEpisode(id: String?) {
        val previous = page.episode
        page = page.copy(episode = id)
        focus.target = if (id != null) "action:play" else previous?.let { "item:$it" }
    }
    fun exitPlayer(current: NativePlayback, owner: Long) {
        if (playback !== current || !recovery.retain(owner, current)) return
        focusedControls[page.entry] = "action:play"
        playback = null
        refresh()
    }
    val back: () -> Boolean = {
        when { playback?.finishPreview(false) == true -> true
            playback != null && !playback!!.completed && presentation.exitFullscreen() -> true
            playback != null -> { playback?.let { it.stop("back"); exitPlayer(it, playbackOwner) }; true }
            expanded -> { leaveMenu(); true }
            page.episode != null -> { selectEpisode(null); true }
            page.search.settings && page.screen == "search" -> { page = page.copy(search = page.search.copy(settings = false)); true }
            history.canGoBack -> { returnToPrevious(); true }
            page.screen != "home" -> { forget(page); changePage(Page()); true }
            else -> false }
    }
    SideEffect { registerBack(back) }
    if (playback != null) {
        val currentPlayback = playback!!
        val currentOwner = playbackOwner
        key(currentPlayback) {
            EpisodePlayback(currentPlayback, playingItem!!, page.library, television, presentation,
                current = { recovery.current(currentOwner) && playback === currentPlayback },
                exit = { exitPlayer(currentPlayback, currentOwner) }) { next ->
                if (recovery.current(currentOwner) && playback === currentPlayback) {
                    playback = null
                    views.removeState(page.entry)
                    scrollPositions.remove(page.entry)
                    focusedControls[page.entry] = "action:play"
                    page = page.copy(id = next.parent ?: next.id, episode = next.id.takeIf { next.parent != null })
                    play(next, page.library, PlaybackStartPolicy.RESUME)
                }
            }
        }
        return
    }
    val destination = when (if (page.screen == "detail") history.lastOrNull()?.screen else page.screen) {
        "home" -> Destination.HOME
        "search" -> Destination.SEARCH
        "profile" -> Destination.SETTINGS
        else -> Destination.LIBRARIES
    }
    val keyboard = LocalSoftwareKeyboardController.current
    val menu: @Composable () -> Unit = {
        CatalogNavigation(destination, store.libraries.resolveLibrary(page.library)?.id.orEmpty(), expanded,
            status, sidebarFocus, { focus.last != null && focus.target == null && !loadingHome }, { keyboard?.hide(); expanded = true }, ::leaveMenu, refreshCatalog, select = { target ->
            expanded = false
            if (page.screen == "search" && target == Destination.SEARCH) {
                focus.focusQuery = true
                return@CatalogNavigation
            }
            when (target) {
                Destination.HOME -> { history.clear().forEach(::forget); forget(page); changePage(Page()) }
                Destination.SEARCH -> openSearch()
                Destination.SETTINGS -> navigate(Page("profile", page.library))
                Destination.LIBRARIES -> navigate(Page("browse"))
            }
        }, openLibrary = { expanded = false; navigate(Page("browse", it)) })
    }
    val content: @Composable () -> Unit = {
        CompositionLocalProvider(LocalEntryRead provides EntryRead(page.entry, readEpoch, entryPages, peoplePages)) {
        views.SaveableStateProvider(page.entry) { key(page.entry) {
            val entry = page.entry
            val scroll = rememberScrollState()
            val restore = remember(entry) { scrollPositions[entry] ?: scroll.value }
            DisposableEffect(entry, scroll) {
                onDispose { if (page.entry == entry || history.any { it.entry == entry }) scrollPositions[entry] = scroll.value }
            }
            LaunchedEffect(entry, scroll) {
                if (restore > 0) {
                    withTimeoutOrNull(1500) { snapshotFlow { scroll.maxValue }.first { it != Int.MAX_VALUE && it >= restore } }
                    scroll.scrollTo(restore.coerceAtMost(scroll.maxValue.coerceAtLeast(0)))
                }
            }
            Column(Modifier.fillMaxSize().testTag("content").verticalScroll(scroll)
                .padding(horizontal = if (television) 20.dp else 16.dp, vertical = if (television) 24.dp else 16.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp)) {
            recovery.visible?.let { stopped ->
                val owner = recovery.capture()
                if (stopped.stopOutcome != StopOutcome.CONFIRMED) {
                    StatusLabel(stopped.message)
                    if (stopped.cleanupOpen) Label("Close the previous session before you play another title.", muted = true)
                    StopRecoveryActions(stopped) { recovery.owns(owner, stopped) }
                }
            }
            if (page.screen == "detail") Breadcrumbs(page,
                listOfNotNull(detail?.item?.takeIf { page.episode != null }) + detail?.ancestors.orEmpty(),
                page.episode == null && history.lastOrNull()?.screen == "search", { back() }) {
                if (it.id == page.id && page.episode != null) selectEpisode(null) else navigate(it)
            }
            if (loadingHome) {
                StatusLabel("Loading catalog…", Modifier.testTag("data-loading"), busy = true)
                LoadingPosters()
            }
            else if (needsCatalog && error != null && store.homeScope != homeScope) PageReadError(error!!, "Retry") { reload++ }
            else when (page.screen) {
                "profile" -> {
                    ProfileSettings(back = { back() }, onReplacing = {
                        recovery.replaceProfile()
                        store.clearProfileReads()
                    }, onChanged = refresh)
                }
                "home" -> {
                    if (error != null) PageReadError(error!!, "Retry", actionDescription = "Retry catalog", retry = refreshCatalog)
                    val rows = store.homeRows.filter { it.items.isNotEmpty() || it.error != null }
                    val first = rows.indexOfFirst { it.items.isNotEmpty() }
                    Column(Modifier.padding(start = 6.dp).testTag("home-scope")) {
                        Heading("Home")
                        if (page.library.isNotEmpty() && page.library != "all") {
                            Label(store.libraryTitle(page.library), muted = true, size = 14)
                        }
                    }
                    if (first < 0 && error == null) {
                        if (rows.isEmpty()) Label("No titles on Home. Browse libraries to find titles.", muted = true)
                        Action("Browse libraries", icon = Symbol.LIBRARIES, initial = true) { navigate(Page("browse")) }
                    }
                    rows.forEachIndexed { index, (name, items, rowError, id) -> key(id) {
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Box(Modifier.padding(start = 6.dp)) { Heading(name, small = true) }
                            if (rowError != null) PageReadError(rowError, "Retry", actionDescription = "Retry $name", retry = refreshCatalog)
                            if (items.isNotEmpty()) BoxWithConstraints(Modifier.fillMaxWidth()) {
                                val wide = id == "continue-watching"
                                val width = when {
                                    wide && maxWidth < 540.dp -> minOf(252.dp, (maxWidth - 36.dp).coerceAtLeast(120.dp))
                                    wide -> if (television) 226.dp else 304.dp
                                    television -> 114.dp
                                    else -> 136.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.4f)
                                }
                                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                    items.forEachIndexed { position, item -> key(item.id) {
                                        PosterCard(item, width, wide = wide, focusKey = "$id:${item.id}",
                                            initial = index == first && position == 0,
                                            modifier = if (television && position == 0) Modifier.focusProperties { left = sidebarFocus } else Modifier
                                        ) { navigate(Page("detail", page.library, item.id)) }
                                    } }
                                }
                            }
                        }
                    } }
                }
                "search" -> {
                    if (page.search.person != null) Action("Back", icon = Symbol.BACK, quiet = true) { back() }
                    Heading("Search")
                    SearchPanel(page.library, page.search.copy(types = page.search.types.ifEmpty { preferredTypes }), television,
                        setLibrary = { page = page.copy(library = it); persist { store.update(library = it) } },
                        change = { next ->
                            val previous = page.search
                            page = page.copy(search = next)
                            if (next.types != previous.types && next.types.isNotEmpty()) persist { store.update(types = next.types) }
                            if (next.methods != previous.methods) persist { store.update(methods = next.methods) }
                            if (next.source != previous.source) persist { store.update(source = next.source) }
                        }, pick = { openSearch(it) }) { navigate(Page("detail", page.library, it.id)) }
                }
                "browse", "detail" -> {
                    val detailItem = detail?.item
                    when {
                        detailError && page.screen == "detail" && detailItem == null -> PageReadError("Could not load title details.", "Retry", refresh)
                        page.screen == "browse" && page.library.isEmpty() -> {
                            Heading("Libraries")
                            BoxWithConstraints(Modifier.fillMaxWidth()) {
                                val width = (maxWidth + 16.dp) / maxOf(1, ((maxWidth.value + 16) / 264).toInt()) - 16.dp
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                                    store.libraries.forEachIndexed { index, library ->
                                        Action(library.title, Modifier.width(width).heightIn(min = 72.dp), initial = index == 0,
                                            forward = true, focusKey = "library:${library.id}") { navigate(Page("browse", library.id)) }
                                    }
                                }
                            }
                        }
                        page.screen == "browse" -> {
                            Heading(store.libraryTitle(page.library).ifBlank { "Libraries" })
                            LibraryGrid(page.library, television, reload) { navigate(Page("detail", page.library, it.id)) }
                        }
                        detailItem == null -> StatusLabel("Loading details…", busy = true)
                        else -> {
                            if (detailError) PageReadError("Could not refresh title details.", "Retry", refresh)
                            val progress = if (store.requestScope(page.library) == store.homeScope)
                                store.homeRows.find { it.id == "continue-watching" }?.items?.find { it.id == page.id }?.record?.progressPercent
                            else null
                            val item = if (detailItem.progress == null && progress != null)
                                detailItem.copy(record = detailItem.record.copy(progressPercent = progress)) else detailItem
                            if (page.episode == null || item.kind != "Season") {
                                Detail(item, television, page.library, watch, refresh) { policy ->
                                    play(item, page.library, policy)
                                }
                                People("Crew", item.crew, television) { openSearch(it) }
                                People("Cast", item.cast, television) { openSearch(it) }
                            }
                            if (item.kind == "Season") {
                                EpisodeList(item, page.library, page.episode, episodes, scroll, readEpoch, television, refresh,
                                    select = ::selectEpisode, person = { openSearch(it) },
                                    play = { episode, policy -> play(episode, page.library, policy) })
                            } else if (item.kind == "Series") {
                                ChildrenGrid(item, page.library, television, reload) { navigate(Page("detail", page.library, it.id)) }
                            }
                        }
                    }
                }
            }
            if (store.saving) StatusLabel("Saving preferences…", busy = true)
            if (settingsError) StatusLabel("Could not apply the setting. Choose an available option.", muted = false)
            store.localSettings.warning?.let {
                PageReadError("Settings apply for this session but are not saved.", "Retry saving settings") { scope.launch { store.retrySettings() } }
            }
            Spacer(Modifier.height(12.dp))
        } } } }
    }
    val base = Modifier.fillMaxSize().background(LocalScreenroomColors.current.background).safeDrawingPadding()
        .onPreviewKeyEvent { it.type == KeyEventType.KeyDown && it.key == Key.Escape && back() }
    val body: @Composable (Modifier) -> Unit = { modifier ->
        Box(modifier.focusRequester(contentFocus).onFocusChanged { if (it.hasFocus) expanded = false }.focusGroup()) {
            CompositionLocalProvider(LocalFocusReturn provides focus) { content() }
        }
    }
    val margin = with(LocalDensity.current) { 6.dp.toPx() }
    CompositionLocalProvider(LocalBringIntoViewSpec provides remember(margin) { NearestVisibleFocus(margin) }) {
        if (page.screen == "profile") body(base)
        else if (television) Row(base) { menu(); body(Modifier.weight(1f)) }
        else Column(base.imePadding()) { body(Modifier.weight(1f)); menu() }
    }
}

@Composable
internal fun Label(text: String, modifier: Modifier = Modifier, muted: Boolean = false, size: Int = 16) {
    val colors = LocalScreenroomColors.current
    BasicText(text, modifier, style = BodyStyle.copy(color = if (muted) colors.secondary else colors.text, fontSize = size.sp, lineHeight = (size + 6).sp))
}

@Composable
private fun StatusLabel(text: String, modifier: Modifier = Modifier, muted: Boolean = true, size: Int = 14, busy: Boolean = false) {
    val colors = LocalScreenroomColors.current
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        if (busy) DotActivity() else if (!muted) DotIcon(PlayerSymbol.ERROR, Modifier.size(22.dp))
        BasicText(text, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            style = BodyStyle.copy(color = if (muted) colors.accent else colors.error, fontSize = size.sp, lineHeight = (size + 6).sp))
    }
}

@Composable
internal fun Heading(text: String, small: Boolean = false) {
    val size = if (LocalTelevision.current) { if (small) 18 else 26 } else if (small) 22 else 32
    BasicText(text, Modifier.semantics { heading() }, style = BodyStyle.copy(color = LocalScreenroomColors.current.bright, fontSize = size.sp, lineHeight = (size + 6).sp, fontWeight = FontWeight.SemiBold))
}

@Composable
internal fun Action(label: String, modifier: Modifier = Modifier, selected: Boolean? = null, enabled: Boolean = true,
    visible: String = label, quiet: Boolean = false, checked: Boolean? = null, hideChildSemantics: Boolean = visible != label,
    icon: Symbol? = null, primary: Boolean = false, initial: Boolean = false, focusKey: String = label,
    forward: Boolean = false, click: () -> Unit) {
    var focus by remember { mutableStateOf(false) }
    val colors = LocalScreenroomColors.current
    val showFocus = keyboardNavigation() && focus
    val active = selected == true || checked == true
    val ink = when {
        !enabled -> colors.secondary
        primary || active || showFocus -> colors.cream
        quiet -> colors.secondary
        else -> colors.bright
    }
    Row(modifier.returnableFocus("action:$focusKey", enabled, initial).onFocusChanged { focus = it.isFocused }
        .dotControl(showFocus, outlined = true, plated = !quiet, primary = primary)
        .semantics {
            contentDescription = label
            if (checked != null) toggleableState = if (checked) androidx.compose.ui.state.ToggleableState.On else androidx.compose.ui.state.ToggleableState.Off
            else if (selected != null) this.selected = selected
        }
        .clickable(enabled = enabled, role = if (checked == null) Role.Button else Role.Checkbox, onClick = click)
        .sizeIn(minWidth = 48.dp, minHeight = 48.dp).padding(horizontal = if (primary) 24.dp else 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
        if (icon != null) Glyph(icon, ink, Modifier.size(if (primary) 26.dp else 20.dp))
        val text = when {
            forward -> Modifier.weight(1f)
            checked != null || selected != null -> Modifier.weight(1f, fill = false)
            else -> Modifier
        }
        if (visible.isNotEmpty()) BasicText(visible, if (hideChildSemantics) text.clearAndSetSemantics {} else text,
            style = BodyStyle.copy(color = ink, fontSize = if (primary) 17.sp else 15.sp,
                fontWeight = if (primary) FontWeight.SemiBold else FontWeight.Medium))
        if (active) SelectionDot() else if (checked != null || selected != null) Spacer(Modifier.size(8.dp))
        if (forward) Glyph(Symbol.RIGHT, colors.secondary)
    }
}

@Composable
private fun Breadcrumbs(page: Page, ancestors: List<Title>, returnSearch: Boolean, back: () -> Unit, navigate: (Page) -> Unit) {
    Row(Modifier.fillMaxWidth().testTag("breadcrumbs").horizontalScroll(rememberScrollState()).padding(6.dp), verticalAlignment = Alignment.CenterVertically) {
        Action(if (returnSearch) "Search results" else "Back", quiet = true, icon = Symbol.BACK, click = back)
        BreadcrumbSeparator()
        Action(LocalCore.current.libraryTitle(page.library).ifBlank { "Libraries" }, quiet = true) { navigate(Page("browse", page.library)) }
        ancestors.asReversed().forEach { ancestor ->
            BreadcrumbSeparator()
            Action(ancestor.title, quiet = true, focusKey = ancestor.id) { navigate(Page("detail", page.library, ancestor.id)) }
        }
    }
}

@Composable
private fun BreadcrumbSeparator() = Glyph(Symbol.RIGHT, LocalScreenroomColors.current.secondary, Modifier.size(16.dp))

@Composable
private fun Poster(item: Title, width: Dp, decorative: Boolean = false, landscape: Boolean = false) {
    Box(Modifier.width(width).height(width * if (landscape) 9f / 16 else 1.5f).clip(RoundedCornerShape(10.dp)).semantics {
        if (!decorative && item.playbackAccessibility.isNotEmpty()) stateDescription = item.playbackAccessibility
    }) {
        val artwork = item.artwork
        val fallback = if (landscape) item.labels(true).number ?: item.title else item.labels().heading
        ArtImage(artwork, Modifier.fillMaxSize(), fallback)
        item.progress?.let { progress ->
            DotLevel(progress / 100f, Modifier.align(Alignment.BottomStart).background(Color.Black.copy(alpha = .72f)).padding(6.dp))
        }
        item.record.watched?.let { WatchedBadge(it) }
    }
}

@Composable
private fun BoxScope.WatchedBadge(watched: Boolean) {
    val ink = LocalScreenroomColors.current.cream
    Canvas(Modifier.align(Alignment.TopEnd).padding(8.dp).size(22.dp)) {
        drawCircle(Color(0xee101113))
        if (watched) drawCircle(ink, 7.dp.toPx())
        else drawCircle(ink, 6.dp.toPx(), style = Stroke(2.dp.toPx()))
    }
}

private fun catalogItemTestTag(id: String): String = "screenroom_item_" +
    id.toByteArray(Charsets.UTF_8).joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }

@OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@Composable
private fun PosterCard(item: Title, width: Dp, modifier: Modifier = Modifier, initial: Boolean = false, seasonContext: Boolean = false,
    wide: Boolean = false, focusKey: String = item.id, open: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val labels = item.labels(seasonContext)
    val colors = LocalScreenroomColors.current
    val tv = LocalTelevision.current
    val show = keyboardNavigation() && focused
    val card = modifier.padding(6.dp).width(width).returnableFocus("item:$focusKey", initial = initial).onFocusChanged { focused = it.isFocused }
        .testTag(catalogItemTestTag(item.id))
        .semantics { testTagsAsResourceId = true; contentDescription = item.accessibility(seasonContext) }
        .clickable(role = Role.Button, onClick = open)
    val secondary = if (!wide && item.kind in setOf("Movie", "Series"))
        listOfNotNull(item.year.takeIf { it > 0u }?.toString(), item.kind).joinToString(" · ")
    else listOfNotNull(labels.number, labels.subtitle.takeUnless { it == "0" && item.kind == "Movie" }).joinToString(" · ")
    if (wide) {
        ContinueCard(item, labels.primary, secondary, width, card.focusRing(show))
        return
    }
    Column(card, verticalArrangement = Arrangement.spacedBy(7.dp)) {
        Box(Modifier.focusRing(show).clearAndSetSemantics {}) { Poster(item, width, decorative = true, landscape = seasonContext) }
        Column(Modifier.clearAndSetSemantics {}, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (labels.primary.isNotEmpty()) BasicText(labels.primary,
                style = BodyStyle.copy(color = if (show) colors.cream else colors.text, fontSize = if (tv) 14.sp else 15.sp, lineHeight = if (tv) 17.sp else 21.sp, fontWeight = FontWeight.SemiBold),
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (secondary.isNotBlank()) BasicText(secondary,
                style = BodyStyle.copy(color = if (seasonContext) colors.text else colors.secondary,
                    fontSize = if (tv) 12.sp else 14.sp, lineHeight = if (tv) 15.sp else 20.sp),
                maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun ContinueCard(item: Title, title: String, subtitle: String, width: Dp, modifier: Modifier) {
    val colors = LocalScreenroomColors.current
    val tv = LocalTelevision.current
    val shape = RoundedCornerShape(12.dp)
    Box(modifier.clip(shape).background(colors.surface).border(1.dp, colors.line, shape)) {
        Box(Modifier.matchParentSize().clearAndSetSemantics {}) {
            if (item.artwork != null) {
                ArtImage(item.artwork, Modifier.align(Alignment.CenterEnd).fillMaxHeight().fillMaxWidth(.35f), "")
            }
            item.record.watched?.let { WatchedBadge(it) }
        }
        Column(Modifier.fillMaxWidth(if (item.artwork == null) 1f else .65f).heightIn(min = width * .525f)
            .padding(if (tv) 10.dp else 14.dp).clearAndSetSemantics {},
            verticalArrangement = Arrangement.SpaceBetween) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                BasicText(title.ifBlank { "Episode" }, style = BodyStyle.copy(color = colors.bright, fontWeight = FontWeight.SemiBold,
                    fontSize = if (tv) 15.sp else 17.sp, lineHeight = if (tv) 18.sp else 21.sp), maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (subtitle.isNotBlank()) BasicText(subtitle, style = BodyStyle.copy(color = colors.secondary,
                    fontSize = if (tv) 12.sp else 14.sp, lineHeight = if (tv) 15.sp else 19.sp), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            item.progress?.let { progress ->
                Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Label("$progress% complete", size = if (tv) 12 else 13, muted = true)
                    DotLevel(progress / 100f)
                }
            }
        }
    }
}

@Composable
private fun gridWidth(available: Int, cell: Int) = with(LocalDensity.current) {
    val gap = 4.dp.roundToPx()
    val columns = maxOf(1, (available + gap) / cell.dp.roundToPx())
    ((available + gap) / columns - 2 * 6.dp.roundToPx() - gap).coerceAtLeast(1).toDp()
}

@Composable
private fun PosterGrid(items: List<Title>, tv: Boolean, entryFocus: Boolean = true, season: Title? = null, open: (Title) -> Unit) {
    val sidebar = LocalFocusReturn.current?.sidebar
    val grid = if (tv && sidebar != null) Modifier.focusProperties {
        onExit = { if (requestedFocusDirection == FocusDirection.Left) sidebar.requestFocus() }
    }.focusGroup() else Modifier
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val width = if (season?.kind == "Season") gridWidth(constraints.maxWidth, if (tv) 220 else 192)
            else minOf(188.dp, gridWidth(constraints.maxWidth, if (tv) 134 else 138))
        FlowRow(grid.testTag("poster-grid"), horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            items.forEachIndexed { index, item -> key(item.id) {
                val shortEpisode = episodeSeasonContext(item.kind, item.parent, season?.kind, season?.id)
                PosterCard(item, width, initial = entryFocus && index == 0, seasonContext = shortEpisode) { open(item) }
            } }
        }
    }
}

@Composable
private fun Detail(item: Title, tv: Boolean, library: String, watch: WatchAction, refresh: () -> Unit,
    initial: Boolean = true, play: (PlaybackStartPolicy) -> Unit) {
    val playable = item.kind in setOf("Movie", "Episode")
    val summary: @Composable (Boolean) -> Unit = { compact ->
        Column(Modifier.testTag("title-details"), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Heading(item.title, small = compact)
            Label(listOfNotNull(item.kind, item.year.takeIf { it > 0u }?.toString()).joinToString(" · "), muted = true)
            val details = listOfNotNull(item.meta.takeIf { it.isNotBlank() }, item.runtime,
                item.record.runtime?.note?.takeIf { it.isNotBlank() && item.runtime?.contains(it) != true },
                item.date.takeIf { item.kind == "Episode" && it.isNotBlank() }?.let { "Aired $it" }).distinct()
            if (details.isNotEmpty()) Label(details.joinToString(" · "), muted = true, size = if (compact) 14 else 16)
            ProviderLinks(item, initial = initial && !playable && item.overview.isBlank() && item.kind != "Collection")
        }
    }
    val info: @Composable () -> Unit = {
        val resume = item.progress?.takeIf { it in 1..99 }
        if (playable) FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            val width = if (!tv && resume == null) Modifier.fillMaxWidth() else Modifier.widthIn(min = 144.dp)
            Action(if (resume == null) "Play" else "Resume", width.testTag("play-title").semantics {
                if (resume != null) stateDescription = "$resume% complete"
            },
                icon = Symbol.PLAY, primary = true, initial = true, focusKey = "play") { play(PlaybackStartPolicy.RESUME) }
            if (resume != null) Action("Start over") { play(PlaybackStartPolicy.BEGINNING) }
        }
        WatchActions(item, library, watch, refresh)
        if (item.overview.isNotBlank()) Label(item.overview, Modifier.readingFocus("overview:${item.id}", initial = initial && !playable).padding(4.dp))
        if (item.kind == "Collection") {
            Label("The catalog doesn’t list the titles in this collection.",
                Modifier.readingFocus("collection", initial = item.overview.isBlank()).padding(4.dp), muted = true)
        }
    }
    BoxWithConstraints(Modifier.widthIn(max = if (tv) 1280.dp else 1120.dp).fillMaxWidth().testTag("detail-header")) {
        val width = maxWidth
        if (maxWidth >= 640.dp) Row(horizontalArrangement = Arrangement.spacedBy(28.dp)) {
            Box(Modifier.testTag("detail-poster")) { Poster(item, if (tv) 140.dp else 200.dp) }
            Column(Modifier.weight(1f).widthIn(max = if (tv) 680.dp else 760.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                summary(false)
                info()
            }
        } else Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(20.dp)) {
            if (width >= 308.dp * LocalDensity.current.fontScale) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                    Box(Modifier.testTag("detail-poster")) { Poster(item, minOf(width * .32f, 160.dp)) }
                    summary(true)
                }
            } else {
                Box(Modifier.align(Alignment.CenterHorizontally).testTag("detail-poster")) { Poster(item, minOf(width * .4f, 160.dp)) }
                summary(false)
            }
            info()
        }
    }
}

@Composable
private fun Modifier.readingFocus(key: String, initial: Boolean = false): Modifier {
    if (!keyboardNavigation()) return this
    var focused by remember { mutableStateOf(false) }
    return returnableFocus(key, initial = initial).onFocusChanged { focused = it.isFocused }.focusRing(focused).focusable()
}

@Composable
private fun SearchPanel(library: String, search: SearchState, tv: Boolean, setLibrary: (String) -> Unit,
    change: (SearchState) -> Unit, pick: (Person) -> Unit, open: (Title) -> Unit) {
    val store = LocalCore.current
    val (query, methods, settings, source, types, mode, person) = search
    fun update(value: String) = change(search.copy(query = value))
    fun setMethods(value: Methods) = change(search.copy(methods = value))
    fun setSource(value: String) = change(search.copy(source = value))
    fun setTypes(value: Set<String>) = change(search.copy(types = value))
    val capabilities = store.capabilities
    LaunchedEffect(capabilities?.sources, source) {
        val supported = capabilities?.allowedSource(source).orEmpty()
        if (supported.isNotEmpty() && supported != source) setSource(supported)
    }
    val libraryName = store.libraryTitle(library)
    val owner = LocalEntryRead.current
    val scope = store.requestScope(library)
    val pages = owner.pages.get(owner.entry, listOf("search", person?.id, query, types.toSet(), methods, source, scope, owner.epoch))
    val people = owner.people.get(owner.entry, listOf(query, scope, owner.epoch))
    val readPeople: suspend (String) -> Pair<List<Person>, String> = { token ->
        val result = coreRequest { store.client.searchPeople(query.trim(), org.screenroom.core.Page(100u, token), scope) }
        result.credits to result.nextPageToken
    }
    val results = pages.records
    var searchStatus by pages::status
    val read: suspend (String) -> Pair<List<Title>, String> = titles@{ token ->
        if (person != null) {
            val result = coreRequest { store.client.listPersonTitles(person.id, query.trim(), org.screenroom.core.Page(100u, token), scope) }
            return@titles result.items.map { it.ui() } to result.nextPageToken
        }
        val supportedSource = requireNotNull(store.capabilities) { "Search capabilities unavailable" }.allowedSource(source)
        check(supportedSource.isNotEmpty()) { "No search sources available" }
        val result = coreRequest { store.client.search(SearchRequest(query, scope.libraryId, SearchTypes("Movie" in types, "Series" in types, "Episode" in types), SearchMethods(methods.titleOnly, methods.text, methods.fuzzy, methods.semantic), supportedSource, org.screenroom.core.Page(100u, token), scope.sourceId)) }
        searchStatus = if (result.degradationReason.isNotBlank())
            "Matching by meaning is unavailable. Results use the other search methods."
        else ""
        result.items.map { it.ui() } to result.nextPageToken
    }
    LaunchedEffect(people, search.wantsPeople) {
        if (!search.wantsPeople || people.loaded) return@LaunchedEffect
        delay(350)
        people.load(reset = true, read = readPeople)
    }
    LaunchedEffect(pages, search.wantsTitles) {
        if (!search.wantsTitles || pages.loaded) return@LaunchedEffect
        delay(350)
        pages.load(reset = true, read = read)
    }
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        var focused by remember { mutableStateOf(false) }
        val colors = LocalScreenroomColors.current
        val fieldFocus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        val focus = LocalFocusReturn.current
        var firstVisit by rememberSaveable { mutableStateOf(true) }
        LaunchedEffect(focus?.focusQuery) {
            val openKeyboard = firstVisit && !tv && person == null
            firstVisit = false
            if (focus != null && (focus.focusQuery || openKeyboard && !focus.menuOpen())) {
                focus.focusQuery = false
                if (fieldFocus.requestFocus() && !tv) keyboard?.show()
            }
        }
        val settingsFocus = remember { FocusRequester() }
        var wasExpanded by remember { mutableStateOf(settings) }
        val physical = keyboardNavigation()
        LaunchedEffect(settings) {
            if (wasExpanded && !settings && physical) settingsFocus.requestFocus()
            wasExpanded = settings
        }
        if (person != null) {
            var chipFocused by remember { mutableStateOf(false) }
            Row(Modifier.returnableFocus("remove-person").onFocusChanged { chipFocused = it.isFocused }
                .dotControl(chipFocused && physical, CircleShape, outlined = true).background(Color(0xFF293242).copy(alpha = .7f))
                .semantics { contentDescription = "Remove ${person.name} filter" }
                .clickable(role = Role.Button) { change(search.filterBy(null)); fieldFocus.requestFocus() }
                .heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Portrait(person, 34.dp)
                Label(person.name, Modifier.weight(1f, fill = false))
                Glyph(Symbol.CLOSE, colors.cream)
            }
        }
        BasicTextField(query, { update(it.take(capabilities?.maximumQueryLength?.coerceAtMost(Int.MAX_VALUE.toUInt())?.toInt() ?: 0)) }, Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .focusRequester(fieldFocus).returnableFocus("search", initial = true).onFocusChanged { focused = it.isFocused }
            .onPreviewKeyEvent {
                when {
                    it.type != KeyEventType.KeyDown || it.isShiftPressed || it.isCtrlPressed || it.isAltPressed -> false
                    tv && query.isEmpty() && it.key == Key.DirectionLeft -> focus?.sidebar?.requestFocus() == true
                    person == null && it.key == Key.DirectionDown -> {
                        keyboard?.hide()
                        settingsFocus.requestFocus()
                    }
                    else -> false
                }
            }
            .border(1.dp, if (focused) colors.cream else colors.line, RoundedCornerShape(16.dp))
            .background(colors.surface, RoundedCornerShape(16.dp)).padding(14.dp).semantics { contentDescription = "Search $libraryName" }.testTag("search-query"), singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { keyboard?.hide(); if (tv && person == null) settingsFocus.requestFocus() }),
            textStyle = BodyStyle.copy(color = colors.bright), cursorBrush = SolidColor(colors.cream),
            decorationBox = { field ->
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Glyph(Symbol.SEARCH, colors.secondary)
                    Box(Modifier.weight(1f)) {
                        if (query.isEmpty()) Label(when {
                            person != null -> "Filter titles"
                            mode == SearchMode.All -> "Titles or people"
                            else -> mode.name
                        }, Modifier.clearAndSetSemantics {}, muted = true)
                        field()
                    }
                }
            })
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (person == null) SearchMode.entries.forEach { choice ->
                Action(choice.name, selected = choice == mode, focusKey = "mode:$choice") {
                    keyboard?.hide()
                    change(search.copy(mode = choice))
                }
            }
            if (person == null) Action("Search settings", Modifier.focusRequester(settingsFocus).semantics { stateDescription = if (settings) "Expanded" else "Collapsed" },
                visible = if (settings) "Hide filters" else "Filters", selected = settings, icon = Symbol.FILTER) {
                keyboard?.hide()
                change(search.copy(settings = !settings))
            }
            if (query.isNotEmpty()) Action("Clear query", icon = Symbol.CLOSE, visible = "Clear", quiet = true) { update(""); fieldFocus.requestFocus() }
        }
        if (settings) Column(Modifier.fillMaxWidth().background(colors.surface, RoundedCornerShape(12.dp)).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (store.libraries.size > 1) {
                Heading("Library", small = true)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    store.libraries.forEach { item ->
                        Action(item.title, selected = item.id == store.libraries.resolveLibrary(library)?.id,
                            focusKey = "scope:${item.id}") { setLibrary(item.id) }
                    }
                }
            }
            if (mode != SearchMode.People) {
            Heading("Catalog source", small = true)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                capabilities?.sources?.forEach { id -> Choice(sourceLabel(id), source == id) { setSource(id) } }
            }
            Label("Catalog, type and method filters apply to titles only.", muted = true, size = 14)
            Heading("Title types", small = true)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                capabilities?.types?.forEach { kind ->
                    val name = when (kind) { "Movie" -> "Movies"; "Series" -> "Shows"; "Episode" -> "Episodes"; else -> kind }
                    Choice(name, kind in types, !(kind in types && types.size == 1)) { setTypes(if (kind in types) types - kind else types + kind) }
                }
            }
            Heading("Search methods", small = true)
            Label("Keep at least one method selected.", muted = true, size = 14)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (capabilities?.methods?.contains("title_only") == true) Choice("Title only", methods.titleOnly, capabilities.canUseTitleOnly()) {
                setMethods(capabilities.toggleTitleOnly(methods))
            }
            val count = listOf(methods.text, methods.fuzzy, methods.semantic).count { it }
            capabilities?.methods?.forEach { method -> when (method) {
                "text" -> Choice(if (methods.titleOnly) "Text (titles only)" else "Text (titles and metadata)", methods.text, !(methods.text && count == 1)) { setMethods(methods.copy(text = !methods.text)) }
                "fuzzy" -> Choice("Match similar titles", methods.fuzzy, !(methods.fuzzy && count == 1)) { setMethods(methods.copy(fuzzy = !methods.fuzzy)) }
                "semantic" -> Choice("Match by meaning", methods.semantic, !methods.titleOnly && !(methods.semantic && count == 1)) { setMethods(methods.copy(semantic = !methods.semantic)) }
            } }
            }
            }
        }
        if (query.isBlank() && person == null) {
            val what = when (mode) {
                SearchMode.All -> "a title or name"
                SearchMode.Titles -> "a title"
                SearchMode.People -> "a name"
            }
            Label("Enter $what to search $libraryName.", muted = true)
        }
        if (search.wantsPeople) {
            val list = key(query, scope.sourceId, scope.libraryId) { rememberLazyListState() }
            if (people.records.isNotEmpty()) People("People", people.records, tv, list, pick)
            PageContinuation(people, "people", "No people found in $libraryName.", "Searching people…",
                nextFocus = { index, value ->
                    list.scrollToItem(index)
                    "People:${value.id}:$index"
                }, read = readPeople)
        }
        if (search.wantsTitles) {
            if (results.isNotEmpty()) Heading("Titles · ${results.size}", small = true)
            if (pages.loaded && searchStatus.isNotEmpty()) StatusLabel(searchStatus)
            Column(Modifier.testTag("search-results"), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                PosterGrid(results, tv, entryFocus = false, open = open)
                PageContinuation(pages, "results", emptyMessage = "No matches in $libraryName. Try another search.",
                    firstLoading = "Searching titles…", nextFocus = { _, title -> "item:${title.id}" }, read = read)
            }
        }
    }
}

@Composable
private fun Choice(name: String, checked: Boolean, enabled: Boolean = true, click: () -> Unit) {
    Action(name, enabled = enabled, checked = checked, hideChildSemantics = true, click = click)
}

@Composable
private fun ProfileSettings(back: () -> Unit, onReplacing: () -> Unit, onChanged: () -> Unit) {
    val backFocus = remember { FocusRequester() }
    val panel = remember {
        movableContentOf { replacing: () -> Unit, changed: () -> Unit -> JellyfinSettings(replacing, changed) }
    }
    BoxWithConstraints(Modifier.fillMaxWidth().widthIn(max = 1160.dp)) {
        val split = maxWidth >= 820.dp
        val categories: @Composable (Modifier) -> Unit = { modifier ->
            Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Heading("Settings")
                SettingsRow("Back", Symbol.BACK, Modifier.focusRequester(backFocus), initial = true, click = back)
                SettingsRow("Profile", Symbol.PROFILE, chosen = true)
            }
        }
        val profile: @Composable (Modifier) -> Unit = { modifier ->
            Column(modifier.onPreviewKeyEvent {
                split && it.type == KeyEventType.KeyDown && it.key == Key.DirectionLeft && backFocus.requestFocus()
            }.focusGroup(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                panel(onReplacing, onChanged)
            }
        }
        if (split) {
            val categoryWidth = minOf(360.dp, maxWidth * .29f)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(maxWidth * .055f)) {
                categories(Modifier.width(categoryWidth))
                profile(Modifier.weight(1f))
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                categories(Modifier.fillMaxWidth())
                profile(Modifier.fillMaxWidth())
            }
        }
    }
}

@Composable
private fun SettingsRow(
    title: String, icon: Symbol, modifier: Modifier = Modifier, value: String = "", chosen: Boolean = false,
    enabled: Boolean = true, initial: Boolean = false, focusKey: String = title, click: (() -> Unit)? = null,
) {
    val colors = LocalScreenroomColors.current
    var focused by remember { mutableStateOf(false) }
    val show = keyboardNavigation() && focused
    val ink = if (show || chosen) colors.cream else colors.text
    val base = modifier.fillMaxWidth().heightIn(min = 48.dp).semantics(mergeDescendants = true) {
        if (chosen) selected = true
    }
    val row = if (click == null) base else base.returnableFocus("settings:$focusKey", enabled, initial)
        .onFocusChanged { focused = it.isFocused }.dotControl(show, RoundedCornerShape(10.dp))
        .clickable(enabled = enabled, role = Role.Button, onClick = click)
    Row(row.padding(horizontal = 12.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        Glyph(icon, ink, Modifier.size(21.dp))
        BasicText(title, Modifier.weight(1f), style = BodyStyle.copy(color = ink))
        if (value.isNotEmpty()) BasicText(value, Modifier.widthIn(max = 132.dp),
            style = BodyStyle.copy(color = colors.accent, fontSize = 14.sp, lineHeight = 19.sp, textAlign = TextAlign.End))
        if (chosen) SelectionDot()
    }
}

@Composable
private fun JellyfinSettings(onReplacing: () -> Unit, onChanged: () -> Unit) {
    val store = LocalCore.current
    val client = remember(store) { store.profileClient() }
    val scope = rememberCoroutineScope()
    var sources by remember { mutableStateOf(emptyList<org.screenroom.core.JellyfinSource>()) }
    var profiles by remember { mutableStateOf(emptyList<org.screenroom.core.JellyfinProfile>()) }
    var source by remember { mutableStateOf(store.pendingProfileSource.orEmpty()) }
    var selected by remember { mutableStateOf("") }
    var link by remember { mutableStateOf<org.screenroom.core.JellyfinLink?>(null) }
    var known by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(true) }
    var changing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var status by remember { mutableStateOf("") }
    val operations = remember { RequestGeneration() }
    DisposableEffect(client, scope) { onDispose { operations.next(); scope.cancel(); client.cancelAll(); client.close() } }
    suspend fun load(target: String = source) {
        val request = operations.next()
        val current = { operations.current(request) }
        busy = true; changing = false; known = false; error = ""; status = ""; profiles = emptyList()
        try { readOperation {
            checkProfileOwner(current)
            client.invalidateReads()
            val available = collectPages { token -> coreRequest { client.listJellyfinSources(org.screenroom.core.Page(100u, token)) }.let { it.sources to it.nextPageToken } }.distinctBy { it.id }
            checkProfileOwner(current)
            sources = available
            source = sources.firstOrNull { it.id == target }?.id ?: sources.firstOrNull()?.id.orEmpty()
            if (source.isNotEmpty()) {
                val choices = collectPages { token -> coreRequest { client.listJellyfinProfiles(source, org.screenroom.core.Page(100u, token)) }.let { it.profiles to it.nextPageToken } }.distinctBy { it.id }
                val mapping = coreRequest { client.getJellyfinLink(source) }
                checkProfileOwner(current)
                profiles = choices; link = mapping
                selected = link?.jellyfinUserId ?: profiles.firstOrNull()?.id.orEmpty()
                known = true
                if (store.pendingProfileSource == source) { store.pendingProfileSource = null; onChanged() }
            }
        } } catch (e: CancellationException) {
             if (current() && currentCoroutineContext().isActive) error = "Could not load Jellyfin profiles."
            else throw e
        }
         catch (_: Exception) { if (current()) error = "Could not load Jellyfin profiles." }
        finally { if (current()) busy = false }
    }
    fun change(profile: String?) {
        if (busy || !known) return
        val request = operations.next()
        val current = { operations.current(request) }
        busy = true; changing = true; known = false; error = ""; status = ""; store.pendingProfileSource = source
        // A dispatched mutation can replace personal identity even if its receipt is lost.
        onReplacing()
        scope.launch {
            try {
                val result = reconcileProfileChange(
                    mutate = {
                        if (profile == null) coreRequest { client.clearJellyfinLink(source) } == source
                        else coreRequest { client.setJellyfinLink(source, profile) }.let { it.sourceId == source && it.jellyfinUserId == profile }
                    },
                    invalidate = { client.invalidateReads() },
                    read = { coreRequest { client.getJellyfinLink(source) } },
                    matches = { if (profile == null) it == null else it != null && it.sourceId == source && it.jellyfinUserId == profile },
                    current = current)
                checkProfileOwner(current)
                link = result.link; known = true; store.pendingProfileSource = null
                selected = link?.jellyfinUserId ?: profiles.firstOrNull()?.id.orEmpty()
                 if (result.confirmed) status = if (profile == null) "Profile unlinked." else "Profile saved."
                 else error = "The change did not take effect. See the current profile below."
                onChanged()
            } catch (e: CancellationException) {
                 if (current() && currentCoroutineContext().isActive) error = "Could not confirm the profile change. Check the current profile without repeating the change."
                else throw e
            }
             catch (_: Exception) { if (current()) error = "Could not confirm the profile change. Check the current profile without repeating the change." }
            finally { if (current()) busy = false }
        }
    }
    LaunchedEffect(store) { load() }
    val inset = Modifier.padding(horizontal = 12.dp)
    Box(inset) { Heading("Jellyfin profile", small = true) }
    Label("Link a profile to resume across devices. This doesn’t sign you in.", inset, muted = true, size = 14)
    if (busy) StatusLabel(if (changing) "Updating profile…" else "Loading Jellyfin profiles…", inset, busy = true)
    if (error.isNotEmpty()) {
        StatusLabel(error, inset, muted = false)
        SettingsRow("Check linked profile", Symbol.REFRESH, enabled = !busy) { scope.launch { load() } }
    }
    if (status.isNotEmpty()) StatusLabel(status, inset)
    if (sources.isNotEmpty()) {
        val group = inset.padding(top = 14.dp).semantics { heading() }
        Label("Server", group, muted = true, size = 14)
        sources.forEach { entry -> key("server:${entry.id}") {
            if (entry.id == source) SettingsRow(entry.displayName, Symbol.SERVER, Modifier.semantics { this.selected = true }, value = "Current")
            else SettingsRow(entry.displayName, Symbol.SERVER, value = "Switch", enabled = !busy,
                focusKey = "server:${entry.id}") { scope.launch { load(entry.id) } }
        } }
        if (known) {
            Label("Profiles", group, muted = true, size = 14)
            if (link == null) StatusLabel("No profile linked.", inset)
            else if (profiles.none { it.id == link?.jellyfinUserId }) StatusLabel("Linked profile is no longer available.", inset)
            if (profiles.isEmpty()) Label("No enabled profiles are available.", inset)
            profiles.forEach { entry -> key("profile:${entry.id}") {
                val linked = entry.id == link?.jellyfinUserId
                val chosen = selected == entry.id
                SettingsRow(entry.displayName, Symbol.PROFILE, value = when {
                    linked -> "Linked"
                    chosen -> "Selected"
                    else -> ""
                }, chosen = chosen, enabled = !busy, focusKey = "profile:${entry.id}") { selected = entry.id }
                if (chosen && !linked) SettingsRow("Link profile", Symbol.FILTER, value = entry.displayName, enabled = !busy) {
                    change(entry.id)
                }
            } }
            if (link != null) {
                Spacer(inset.fillMaxWidth().height(1.dp).background(LocalScreenroomColors.current.line))
                SettingsRow("Unlink profile", Symbol.CLOSE, enabled = !busy) { change(null) }
            }
        }
    } else if (!busy && error.isEmpty()) Label("No Jellyfin servers are available.", inset)
}

@Composable
private fun ArtImage(art: Art?, modifier: Modifier, fallback: String, portrait: Boolean = false) {
    val store = LocalCore.current
    val window = LocalWindowInfo.current.containerSize
    var nearby by remember { mutableStateOf(false) }
    val frame = if (art == null) modifier else modifier.onLayoutRectChanged(throttleMillis = 0, debounceMillis = 0) {
        val rect = it.boundsInWindow
        nearby = rect.right > -rect.width && rect.left < window.width + rect.width &&
            rect.bottom > -rect.height && rect.top < window.height + rect.height
    }
    var failed by remember(art?.url) { mutableStateOf(false) }
    if (art != null && nearby) key(art.url) {
        val bitmap by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, art.url) {
            store.readRefresh.repeatOnRefresh {
                if (value == null) {
                    failed = false
                    try { value = store.artworkRequests.load(art.url) }
                    catch (e: CancellationException) { throw e } catch (_: Exception) { failed = true }
                }
            }
        }
        if (bitmap != null) {
            Image(bitmap!!, art.label.takeIf(String::isNotBlank), frame.clip(RoundedCornerShape(10.dp)).testTag("art-ready"), contentScale = if (art.kind == "logo") ContentScale.Fit else ContentScale.Crop)
            return
        }
    }
    val colors = LocalScreenroomColors.current
    Box(frame.clip(RoundedCornerShape(10.dp)).background(colors.surface).clearAndSetSemantics {
        if (art != null && art.label.isNotBlank()) contentDescription = "Artwork unavailable: ${art.label}"
    }, contentAlignment = Alignment.Center) {
        val waiting = art != null && nearby && !failed
        DotField(Modifier.matchParentSize(), waiting)
        if (waiting) return@Box
        val text = if (portrait) fallback.split(' ').take(2).joinToString("") { it.take(1) } else fallback
        BasicText(text, if (portrait) Modifier else Modifier.padding(12.dp), style = BodyStyle.copy(color = colors.bright,
            fontSize = if (portrait) 18.sp else 15.sp, fontWeight = FontWeight.SemiBold,
            lineHeight = if (portrait) 22.sp else 20.sp, textAlign = TextAlign.Center),
            maxLines = 5, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun Portrait(person: Person, size: Dp) {
    ArtImage(person.artwork, Modifier.size(size).clip(CircleShape), person.name, portrait = true)
}

@Composable
private fun People(title: String, people: List<Person>, tv: Boolean,
    list: androidx.compose.foundation.lazy.LazyListState = rememberLazyListState(), pick: (Person) -> Unit) {
    if (people.isEmpty()) return
    val scope = rememberCoroutineScope()
    val focus = LocalFocusReturn.current
    val width = (if (tv) 128.dp else 120.dp) * LocalDensity.current.fontScale.coerceIn(1f, 1.5f)
    Column(Modifier.fillMaxWidth().testTag("people-$title"), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Heading(title, small = true)
            Spacer(Modifier.weight(1f))
            for (direction in listOf(-1, 1)) {
                val forward = direction > 0
                Action(if (forward) "More $title" else "Previous $title", visible = if (forward) "›" else "‹",
                    quiet = true, enabled = if (forward) list.canScrollForward else list.canScrollBackward) {
                    val step = (list.layoutInfo.visibleItemsInfo.size - 1).coerceAtLeast(1)
                    scope.launch { list.scrollToItem((list.firstVisibleItemIndex + direction * step).coerceIn(people.indices)) }
                }
            }
        }
        LazyRow(Modifier.fillMaxWidth().focusGroup(), state = list, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            itemsIndexed(people, key = { index, person -> "${person.id}:$index" }) { index, person ->
                var focused by remember { mutableStateOf(false) }
                Column(Modifier.width(width).then(if (index == 0 && tv && focus != null) Modifier.focusProperties { left = focus.sidebar } else Modifier)
                    .returnableFocus("$title:${person.id}:$index").onFocusChanged { focused = it.isFocused }
                    .dotControl(focused && keyboardNavigation(), outlined = true)
                    .clickable(role = Role.Button, onClickLabel = "Find titles with ${person.name}") { pick(person) }.padding(6.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Portrait(person, if (tv) 80.dp else 84.dp)
                    Label(person.name, size = 15)
                    if (person.role.isNotBlank()) Label(person.role, muted = true, size = 14)
                    if (person.artwork?.kind == "character still") Label("Character still", muted = true, size = 14)
                }
            }
        }
    }
}

@Composable
private fun LibraryGrid(library: String, tv: Boolean, reload: Int, open: (Title) -> Unit) {
    val store = LocalCore.current
    ItemPages(listOf("library", store.requestScope(library)), reload, tv, read = { token ->
        coreRequest { store.client.listLibraryItems(store.requestScope(library), org.screenroom.core.Page(100u, token)) }.let { it.items.map { item -> item.ui() } to it.nextPageToken }
    }, open = open)
}

@Composable
private fun ChildrenGrid(item: Title, library: String, tv: Boolean, reload: Int, open: (Title) -> Unit) {
    val store = LocalCore.current
    Heading(if (item.kind == "Series") "Seasons" else "Episodes", small = true)
    val initial = item.overview.isBlank() && item.record.providerReferences.none { it.presentation(null, "").url != null }
    ItemPages(listOf("children", item.id, store.requestScope(library)), reload, tv, entryFocus = initial, season = item, read = { token ->
        val result = coreRequest { store.client.listChildren(item.id, org.screenroom.core.Page(100u, token), store.requestScope(library)) }
        val children = result.items.map { child -> child.ui() }
        val complete = token.isEmpty() && result.nextPageToken.isEmpty()
        (if (complete) children.bySeasonOrEpisodeNumber(item) else children) to result.nextPageToken
    }, open = open)
}

private class EpisodeListState {
    var pages by mutableStateOf(IncrementalPages<Title> { it.id })
    var epoch = -1
    var priorScroll: Int? = null
    var detail by mutableStateOf<Title?>(null)
}

@Composable
private fun EpisodeList(season: Title, library: String, selected: String?, state: EpisodeListState, scroll: ScrollState,
    epoch: Int, tv: Boolean, refresh: () -> Unit, select: (String?) -> Unit, person: (Person) -> Unit,
    play: (Title, PlaybackStartPolicy) -> Unit) {
    val store = LocalCore.current
    val scope = store.requestScope(library)
    val watch = remember(selected) { WatchAction() }
    val physical = keyboardNavigation()
    LaunchedEffect(selected) {
        if (selected == null) {
            if (!physical) state.priorScroll?.let { scroll.scrollTo(it) }
            state.priorScroll = null
        } else scroll.scrollTo(0)
    }
    var detailError by remember(selected, epoch) { mutableStateOf(false) }
    val read: suspend (String) -> Pair<List<Title>, String> = { token ->
        val result = coreRequest { store.client.listChildren(season.id, org.screenroom.core.Page(100u, token), scope) }
        result.items.map { it.ui() } to result.nextPageToken
    }
    LaunchedEffect(selected, epoch) {
        state.detail = null
        if (selected == null) return@LaunchedEffect
        try {
            val detail = store.detail(selected, library).item
            check(episodeSeasonContext(detail.kind, detail.parent, season.kind, season.id))
            state.detail = detail
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { detailError = true }
    }
    val pages = state.pages
    LaunchedEffect(epoch, selected, pages.failure, pages.token) {
        if (pages.failure != null && state.epoch == epoch) return@LaunchedEffect
        val count = pages.records.size
        val fresh = if (state.epoch != epoch) IncrementalPages<Title> { it.id } else pages
        while (!fresh.busy && fresh.failure == null && (!fresh.loaded || fresh.token.isNotEmpty() &&
                (fresh.records.size < count || selected != null && fresh.records.none { it.id == selected }))) {
            fresh.load(read = read)
        }
        state.epoch = epoch
        state.pages = fresh
    }
    val items = if (pages.token.isEmpty() && pages.records.size <= 100) pages.records.bySeasonOrEpisodeNumber(season) else pages.records
    if (selected != null) key(selected) {
        val full = state.detail?.takeIf { it.id == selected } ?: items.firstOrNull { it.id == selected }
        Column(Modifier.fillMaxWidth().testTag("inline-episode"), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            if (full != null) {
                val progress = if (scope == store.homeScope) store.homeRows.firstOrNull { it.id == "continue-watching" }
                    ?.items?.firstOrNull { it.id == selected }?.record?.progressPercent else null
                val item = if (full.progress == null && progress != null) full.copy(record = full.record.copy(progressPercent = progress)) else full
                Detail(item, tv, library, watch, refresh) { play(item, it) }
                People("Crew", item.crew, tv, pick = person)
                People("Cast", item.cast, tv, pick = person)
            } else if (!detailError) StatusLabel("Loading details…", busy = true)
            if (detailError) PageReadError("Could not load episode details.", "Retry", refresh)
            Action("Season details", icon = Symbol.UP) { select(null) }
        }
    }
    Heading("Episodes", small = true)
    if (items.isNotEmpty()) BoxWithConstraints(Modifier.fillMaxWidth()) {
        val width = gridWidth(constraints.maxWidth, if (tv) 220 else 192)
        val sidebar = LocalFocusReturn.current?.sidebar
        val grid = if (tv && sidebar != null) Modifier.focusProperties {
            onExit = { if (requestedFocusDirection == FocusDirection.Left) sidebar.requestFocus() }
        }.focusGroup() else Modifier
        FlowRow(grid.fillMaxWidth().testTag("poster-grid"), horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            items.forEachIndexed { index, row -> key(row.id) {
                val active = row.id == selected
                val marker = if (active) Modifier.border(2.dp, LocalScreenroomColors.current.cream, RoundedCornerShape(12.dp)) else Modifier
                PosterCard(row, width, marker.semantics { this.selected = active },
                    initial = selected == null && index == 0 && season.overview.isBlank(), seasonContext = true) {
                    if (selected == null) state.priorScroll = scroll.value
                    select(if (active) null else row.id)
                }
            } }
        }
    }
    if (selected != null && pages.loaded && pages.token.isEmpty() && items.none { it.id == selected }) {
        PageReadError("Episode unavailable in this season.", "Retry", refresh)
    }
    PageContinuation(pages, "episodes", "No episodes found.", nextFocus = { _, title -> "item:${title.id}" }, read = read)
}

@Composable
private fun ItemPages(identity: Any, reload: Int, tv: Boolean, entryFocus: Boolean = true, season: Title? = null,
    read: suspend (String) -> Pair<List<Title>, String>, open: (Title) -> Unit) {
    val owner = LocalEntryRead.current
    val state = owner.pages.get(owner.entry, listOf(identity, owner.epoch, reload))
    LaunchedEffect(state) { if (!state.loaded) state.load(reset = true, read = read) }
    PosterGrid(state.records, tv, entryFocus = entryFocus, season = season, open = open)
    val noun = when (season?.kind) { "Series" -> "seasons"; "Season" -> "episodes"; else -> "titles" }
    PageContinuation(state, noun, emptyMessage = "No $noun found.", nextFocus = { _, title -> "item:${title.id}" }, read = read)
}

@Composable
private fun <T> PageContinuation(state: IncrementalPages<T>, noun: String, emptyMessage: String,
    firstLoading: String = "Loading $noun…", nextFocus: suspend (Int, T) -> String,
    read: suspend (String) -> Pair<List<T>, String>) = key(state) {
    val scope = rememberCoroutineScope()
    val focus = LocalFocusReturn.current
    val physical = keyboardNavigation()
    var continuing by remember { mutableStateOf(false) }
    val message = when {
        state.failure != null -> if (state.records.isEmpty()) "Could not load $noun." else "Could not load more $noun."
        !state.loaded -> firstLoading
        state.busy -> "Loading more $noun…"
        state.records.isEmpty() -> emptyMessage
        state.token.isNotEmpty() && noun != "results" -> "${state.records.size} $noun loaded"
        else -> null
    }
    message?.let { StatusLabel(it, muted = state.failure == null, busy = state.failure == null && (!state.loaded || state.busy)) }
    if (continuing || state.failure != null || state.token.isNotEmpty()) Action(
        if (state.failure != null) "Retry loading $noun" else if (noun == "people") "Load more people" else "Load more",
        visible = if (state.failure == null) "Load more" else "Retry",
        // A disabled clickable drops D-pad focus, which sends Android TV back to the rail.
        modifier = Modifier.semantics { if (state.busy) disabled() },
        initial = state.records.isEmpty(), focusKey = "more:$noun") {
        if (continuing) return@Action
        val origin = focus?.last
        val first = state.records.size
        continuing = true
        scope.launch {
            try {
                state.load(read = read)
                if (physical && focus != null && focus.last === origin && !focus.menuOpen()) {
                    focus.target = state.records.getOrNull(first)?.let { nextFocus(first, it) } ?: "action:more:$noun"
                }
            } finally { continuing = false }
        }
    }
}

@Composable
fun PageReadError(message: String, retryLabel: String, retry: () -> Unit) {
    PageReadError(message, retryLabel, retryLabel, retry)
}

@Composable
private fun PageReadError(message: String, retryLabel: String, actionDescription: String, retry: () -> Unit) {
    StatusLabel(message, muted = false)
    Action(actionDescription, visible = retryLabel, initial = actionDescription == "Retry", icon = Symbol.REFRESH, click = retry)
}

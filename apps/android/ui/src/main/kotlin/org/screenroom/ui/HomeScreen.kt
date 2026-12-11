@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package org.screenroom.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.foundation.focusGroup
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.geometry.Offset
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
import kotlinx.coroutines.Job
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import org.screenroom.core.SearchRequest
import org.screenroom.core.SearchTypes
import org.screenroom.core.SearchMethods

private data class SearchState(val query: String = "", val methods: Methods = Methods(), val settings: Boolean = false, val source: String = "", val types: Set<String> = emptySet())
private data class Page(val screen: String = "home", val library: String = "", val id: String? = null, val search: SearchState = SearchState(), val entry: String = java.util.UUID.randomUUID().toString())
private val LocalTvFocusReturn = compositionLocalOf<((FocusRequester) -> Unit)?> { null }
private class FocusReturn(val target: String?, val record: (String) -> Unit)
private val LocalFocusReturn = compositionLocalOf<FocusReturn?> { null }
private class EntryRead(val entry: String, val epoch: Int, val pages: EntryPages<Title>)
private val LocalEntryRead = staticCompositionLocalOf<EntryRead> { error("Missing navigation read owner") }

@Composable
private fun returnableTvFocus(identity: String? = null, enabled: Boolean = true): Modifier {
    val record = LocalTvFocusReturn.current ?: return Modifier
    val restoration = LocalFocusReturn.current
    val requester = remember { FocusRequester() }
    LaunchedEffect(identity, enabled) { if (enabled && identity != null && restoration?.target == identity) requester.requestFocus() }
    return Modifier.focusRequester(requester).onFocusChanged {
        if (it.isFocused) { record(requester); if (identity != null) restoration?.record?.invoke(identity) }
    }
}

private object NearestVisibleFocus : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float = when {
        offset < 0 -> offset
        offset + size > containerSize -> offset + size - containerSize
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
            Label("Screenroom needs a valid server address to open the catalog.")
        }
        return
    }
    val context = androidx.compose.ui.platform.LocalContext.current
    val settingsStore = remember(context, settingsNamespace, settings) { settings ?: SettingsStore(context, settingsNamespace) }
    val store = remember(endpoint, userId, settingsStore) { CoreStore(endpoint, userSelector(endpoint, userId), settingsStore) }
    DisposableEffect(store) { onDispose { store.artworkRequests.close(); store.client.cancelAll(); store.client.close() } }
    key(store) { CompositionLocalProvider(LocalCore provides store) { CoreHomeScreen(television, registerBack) } }
}

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun CoreHomeScreen(television: Boolean, registerBack: (() -> Boolean) -> Unit) {
    val store = LocalCore.current
    val catalog = store.catalog
    val scope = rememberCoroutineScope()
    val context = androidx.compose.ui.platform.LocalContext.current
    var playback by remember { mutableStateOf<NativePlayback?>(null) }
    val recovery = remember { ProfileRecovery<NativePlayback>() }
    var playbackOwner by remember { mutableLongStateOf(recovery.capture()) }
    val presentation = remember { PlaybackPresentation() }
    var playbackTitle by remember { mutableStateOf("") }
    val views = rememberSaveableStateHolder()
    val focusedControls = remember { mutableMapOf<String, String>() }
    val scrollPositions = remember { mutableMapOf<String, Int>() }
    val entryPages = remember { EntryPages<Title>(id = { it.id }) }
    val readEpoch by store.readRefresh.generation.collectAsState()
    DisposableEffect(store) { onDispose { playback?.stop("client_changed") } }
    fun play(item: Title, library: String) {
        if (playback != null || recovery.visible?.cleanupOpen == true) return
        playbackOwner = recovery.capture()
        presentation.fullscreen = false
        playbackTitle = item.title
        playback = NativePlayback(context, store.profileClient(), item.id, store.requestScope(library))
    }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var status by rememberSaveable { mutableStateOf("") }
    var page by remember { mutableStateOf(Page(library = store.preferences.scope?.libraryId.orEmpty())) }
    var homeScope by remember { mutableStateOf(store.requestScope(page.library)) }
    LaunchedEffect(reload, homeScope) {
        val reportRefresh = status == "Refreshing catalog…"
        loading = store.catalog.isEmpty() || store.homeScope != homeScope; error = null
        try { store.bootstrap(homeScope); if (reportRefresh && status.isNotEmpty()) status = "Catalog refreshed." }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { error = "Could not load the catalog."; if (reportRefresh && status.isNotEmpty()) status = error!! }
        finally { loading = false }
    }
    val history = remember { NavigationHistory<Page>() }
    var expanded by rememberSaveable { mutableStateOf(false) }
    val preferredTypes = store.capabilities?.allowedTypes(store.preferences.types).orEmpty()
    val refresh: () -> Unit = { store.refreshReads(); reload++ }
    val refreshCatalog: () -> Unit = { status = "Refreshing catalog…"; refresh() }
    var detail by remember { mutableStateOf<Pair<Title, List<Title>>?>(null) }
    var detailLoading by remember { mutableStateOf(false) }
    var detailError by remember { mutableStateOf(false) }
    val detailRequests = remember { RequestGeneration() }
    LaunchedEffect(page.screen, page.library, page.id, reload) {
        val request = detailRequests.next()
        detail = null; detailError = false
        if (page.screen == "detail" && page.id != null) {
            detailLoading = true
            try { val response = store.detail(page.id!!, page.library); if (detailRequests.current(request)) detail = response }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { if (detailRequests.current(request)) detailError = true }
            finally { if (detailRequests.current(request)) detailLoading = false }
        }
    }
    val contentFocus = remember { FocusRequester() }
    val sidebarFocus = remember { FocusRequester() }
    var lastContentFocus by remember(page.screen, page.library, page.id) { mutableStateOf<FocusRequester?>(null) }
    var settingsError by rememberSaveable { mutableStateOf(false) }
    fun persist(change: suspend () -> Unit) { scope.launch {
        try { change(); settingsError = false }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { settingsError = true }
    } }
    fun changePage(next: Page) {
        page = next
        status = ""
        persist { store.update(library = next.library) }
        if (next.screen == "home") homeScope = store.requestScope(next.library)
    }
    fun forget(entry: Page) { views.removeState(entry.entry); focusedControls.remove(entry.entry); scrollPositions.remove(entry.entry); entryPages.remove(entry.entry) }
    fun navigate(next: Page) { history.push(page)?.let(::forget); changePage(next) }
    fun returnToPrevious() { val departed = page; changePage(history.pop()); forget(departed) }
    val back: () -> Boolean = {
        when { playback != null && presentation.exitFullscreen() -> true
            playback != null -> { playback?.let { it.stop("back"); recovery.retain(playbackOwner, it) }; playback = null; store.refreshReads(); reload++; true }
            page.search.settings && page.screen == "search" -> { page = page.copy(search = page.search.copy(settings = false)); true }
            expanded -> { expanded = false; true }
            history.canGoBack -> { returnToPrevious(); true }
            page.screen != "home" -> { forget(page); changePage(Page()); true }
            else -> false }
    }
    SideEffect { registerBack(back) }
    if (playback != null) {
        val currentPlayback = playback!!
        val currentOwner = playbackOwner
        PlaybackScreen(currentPlayback, playbackTitle, television, presentation) {
            if (recovery.current(currentOwner) && playback === currentPlayback) {
                recovery.retain(currentOwner, currentPlayback)
                playback = null
                store.refreshReads(); reload++
            }
        }
        return
    }
    val menu: @Composable () -> Unit = {
        val navigateMenu: (String) -> Unit = { target ->
            expanded = false
            when (target) {
                "Home" -> { history.clear().forEach(::forget); forget(page); changePage(Page()) }
                "Search" -> navigate(Page("search", page.library, page.id, SearchState(types = preferredTypes, methods = store.preferences.methods?.let { Methods(it.text, it.fuzzy, it.semantic, it.titleOnly) } ?: Methods(), source = store.preferences.source)))
                "Jellyfin profile" -> navigate(Page("profile", page.library))
                else -> navigate(Page("browse", target))
            }
        }
        if (television) TvSidebar(expanded, status, sidebarFocus,
            if (page.screen == "home") "Home" else if (page.screen == "search") "Search" else if (page.screen == "profile") "Jellyfin profile" else store.libraries.resolveLibrary(page.library)?.id.orEmpty(),
            { expanded = !expanded }, { expanded = true }, { expanded = false; (lastContentFocus ?: contentFocus).requestFocus() },
             refreshCatalog, navigateMenu)
         else Sidebar(expanded, status, { expanded = !expanded }, refreshCatalog, navigateMenu)
    }
    val content: @Composable () -> Unit = {
        CompositionLocalProvider(LocalEntryRead provides EntryRead(page.entry, readEpoch, entryPages)) {
        views.SaveableStateProvider(page.entry) { key(page.screen, page.library, page.id) {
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
            Column(Modifier.fillMaxSize().testTag("content").verticalScroll(scroll).padding(if (television) 28.dp else 20.dp), verticalArrangement = Arrangement.spacedBy(22.dp)) {
            recovery.visible?.let { stopped ->
                val owner = recovery.capture()
                if (stopped.stopOutcome != StopOutcome.CONFIRMED) {
                    StatusLabel(stopped.message)
                    if (stopped.cleanupOpen) Label("Close the previous session before you play another title.", muted = true)
                    StopRecoveryActions(stopped) { recovery.owns(owner, stopped) }
                }
            }
            if (page.screen != "home" && page.screen != "profile") Breadcrumbs(page,
                if (page.screen == "detail" && history.lastOrNull()?.screen == "search") ({ returnToPrevious() }) else null) { navigate(it) }
            if (loading) StatusLabel("Loading catalog…", Modifier.testTag("data-loading"))
             else if (error != null && (store.homeRows.isEmpty() || store.homeScope != homeScope)) PageReadError(error!!, "Retry") { reload++ }
            else when (page.screen) {
                "profile" -> JellyfinSettings(onReplacing = { recovery.replaceProfile() }, onChanged = { refresh() })
                "home" -> {
                     if (error != null) PageReadError(error!!, "Retry", actionDescription = "Retry catalog", retry = refreshCatalog)
                    val entryFocus = remember { FocusRequester() }
                    val returning = LocalFocusReturn.current?.target != null
                    LaunchedEffect(Unit) { if (television && !returning) entryFocus.requestFocus() }
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                        Heading("Home", modifier = Modifier.testTag("home-scope"))
                        Action("Browse libraries", Modifier.focusRequester(entryFocus).then(if (television) Modifier.focusProperties { left = sidebarFocus } else Modifier)) { navigate(Page("browse")) }
                    }
                    if (store.homeRows.isEmpty() && error == null) Label("No titles on Home. Browse libraries to find titles.", muted = true)
                    store.homeRows.forEach { (name, items, rowError) ->
                        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                            Heading(name, small = true)
                            if (rowError != null) PageReadError(rowError, "Retry", actionDescription = "Retry $name", retry = refreshCatalog)
                            else if (items.isEmpty()) Label("No titles in this row.", muted = true)
                            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                                items.forEach { item -> PosterCard(item, if (television) 220.dp else 144.dp, focusKey = "$name:${item.id}") { navigate(Page("detail", page.library, item.id)) } }
                            }
                        }
                    }
                }
                "search" -> {
                    Heading("Search")
                    SearchPanel(page.library, page.search.query, { page = page.copy(search = page.search.copy(query = it)) }, page.search.types, { types -> page = page.copy(search = page.search.copy(types = types)); persist { store.update(types = types) } },
                        page.search.methods, { value -> page = page.copy(search = page.search.copy(methods = value)); persist { store.update(methods = value) } }, page.search.settings,
                        { page = page.copy(search = page.search.copy(settings = !page.search.settings)) }, page.search.source, { value -> page = page.copy(search = page.search.copy(source = value)); persist { store.update(source = value) } }, television) { navigate(Page("detail", page.library, it.id)) }
                }
                "browse", "detail" -> {
                    val item = detail?.first
                    when {
                        detailError && page.screen == "detail" -> PageReadError("Could not load title details.", "Retry") { reload++ }
                        page.screen == "browse" -> { Heading(store.libraryTitle(page.library).ifBlank { "Libraries" }); LibraryGrid(page.library, television, reload) { navigate(Page("detail", page.library, it.id)) } }
                        detailLoading || item == null -> StatusLabel("Loading details…")
                        item.kind == "Series" || item.kind == "Season" -> {
                            Detail(item, television)
                            ChildrenGrid(item, page.library, television, reload) { navigate(Page("detail", page.library, it.id)) }
                        }
                        else -> Detail(item, television) { play(item, page.library) }
                    }
                }
            }
            if (store.saving) StatusLabel("Saving preferences…")
            if (settingsError) StatusLabel("Could not apply the setting. Choose an available option.", muted = false)
            store.localSettings.warning?.let {
                PageReadError("Settings apply for this session but are not saved.", "Retry saving settings") { scope.launch { store.retrySettings() } }
            }
            Spacer(Modifier.height(12.dp))
        } } } }
    }
    val base = Modifier.fillMaxSize().background(LocalScreenroomColors.current.background).safeDrawingPadding()
    CompositionLocalProvider(LocalBringIntoViewSpec provides NearestVisibleFocus) {
        if (television) Row(base) { menu(); Box(Modifier.weight(1f).focusRequester(contentFocus).onFocusChanged { if (it.hasFocus) expanded = false }.focusGroup()) { CompositionLocalProvider(LocalTvFocusReturn provides { lastContentFocus = it }, LocalFocusReturn provides FocusReturn(focusedControls[page.entry]) { focusedControls[page.entry] = it }) { content() } } }
        else Column(base.imePadding()) { menu(); Box(Modifier.weight(1f)) { content() } }
    }
}

@Composable
private fun TvSidebar(expanded: Boolean, status: String, entryFocus: FocusRequester, destination: String,
    toggle: () -> Unit, enter: () -> Unit, leave: () -> Unit,
    refresh: () -> Unit, navigate: (String) -> Unit) {
    val width = (LocalConfiguration.current.screenWidthDp * .19f).dp.coerceIn(180.dp, 260.dp)
    val colors = LocalScreenroomColors.current
    val scroll = rememberScrollState()
    LaunchedEffect(expanded) { scroll.scrollTo(0) }
    Column(Modifier.width(if (expanded) width else 72.dp).fillMaxHeight().testTag("sidebar")
        .background(colors.surface).onFocusChanged { if (it.hasFocus) enter() }
        .onPreviewKeyEvent { event ->
            if (event.type == KeyEventType.KeyDown && event.key == Key.DirectionRight) { leave(); true }
            else false
        }.focusGroup().padding(horizontal = 8.dp, vertical = 6.dp)) {
        TvSidebarRow(if (expanded) "Collapse sidebar" else "Expand sidebar", "☰", expanded, modifier = Modifier.focusRequester(entryFocus)) { if (expanded) leave() else toggle() }
        Column(Modifier.weight(1f).testTag("sidebar-navigation").verticalScroll(scroll)) {
            val links = listOf(Triple("Home", "Home", "⌂"), Triple("Search", "Search", "⌕"), Triple("Jellyfin profile", "Jellyfin profile", "≡")) + LocalCore.current.libraries.map { Triple(it.id, it.title, "▤") }
            links.forEachIndexed { index, (id, name, icon) ->
                if (expanded && index == 3) Label("Libraries", Modifier.padding(start = 12.dp, top = 6.dp, bottom = 2.dp), muted = true, size = 12)
                TvSidebarRow(name, icon, expanded, selected = destination == id, click = { navigate(id) })
            }
        }
        if (expanded) {
            TvSidebarRow("Refresh", "↻", true, click = refresh)
            if (status.isNotEmpty()) StatusLabel(status, Modifier.padding(start = 12.dp), size = 12)
        }
    }
}

@Composable
private fun TvSidebarRow(label: String, icon: String, expanded: Boolean, modifier: Modifier = Modifier,
     selected: Boolean = false, click: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val colors = LocalScreenroomColors.current
    Row(modifier.fillMaxWidth().height(48.dp).onFocusChanged { focused = it.isFocused }
        .clip(RoundedCornerShape(6.dp)).background(when { focused -> Color(0xff303030); selected -> Color(0xff252525); else -> Color.Transparent })
        .border(if (focused) 2.dp else 1.dp, if (focused) colors.accent else Color.Transparent, RoundedCornerShape(6.dp))
        .semantics { contentDescription = label; this.selected = selected }
        .clickable(role = Role.Button, onClick = click).padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        if (expanded) {
            BasicText(label, Modifier.weight(1f).clearAndSetSemantics {}, style = BodyStyle.copy(color = colors.text, fontSize = 14.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (selected) Box(Modifier.width(3.dp).height(18.dp).background(colors.accent))
        } else Box(Modifier.width(24.dp), contentAlignment = Alignment.Center) { Label(icon, Modifier.clearAndSetSemantics {}, size = 20) }
    }
}

@Composable
internal fun Label(text: String, modifier: Modifier = Modifier, muted: Boolean = false, size: Int = 14) {
    val colors = LocalScreenroomColors.current
    BasicText(text, modifier, style = BodyStyle.copy(color = if (muted) colors.secondary else colors.text, fontSize = size.sp, lineHeight = (size + 6).sp))
}

@Composable
private fun StatusLabel(text: String, modifier: Modifier = Modifier, muted: Boolean = true, size: Int = 14) {
    Label(text, modifier.semantics { liveRegion = LiveRegionMode.Polite }, muted, size)
}

@Composable
internal fun Heading(text: String, small: Boolean = false, modifier: Modifier = Modifier) {
    BasicText(text, modifier.semantics { heading() }, style = BodyStyle.copy(color = LocalScreenroomColors.current.text, fontSize = if (small) 21.sp else 28.sp, lineHeight = if (small) 28.sp else 36.sp, fontWeight = FontWeight.SemiBold))
}

@Composable
internal fun Action(label: String, modifier: Modifier = Modifier, selected: Boolean = false, enabled: Boolean = true, visible: String = label, quiet: Boolean = false, checked: Boolean? = null, hideChildSemantics: Boolean = visible != label, click: () -> Unit) {
    var focus by remember { mutableStateOf(false) }
    val colors = LocalScreenroomColors.current
    val keyboard = LocalInputModeManager.current.inputMode == InputMode.Keyboard
    val showFocus = focus && keyboard
    Row(modifier.then(returnableTvFocus("action:$label", enabled)).onFocusChanged { focus = it.isFocused }.clip(RoundedCornerShape(8.dp))
        .background(if (selected || checked == true || showFocus) Color(0xff303030) else Color.Transparent)
        .border(if (showFocus) 2.dp else 1.dp, if (showFocus) colors.accent else if (quiet) Color.Transparent else Color(0x22ffffff), RoundedCornerShape(8.dp))
        .semantics {
            contentDescription = label
            if (checked != null) toggleableState = if (checked) androidx.compose.ui.state.ToggleableState.On else androidx.compose.ui.state.ToggleableState.Off
            else if (selected) this.selected = true
        }
        .clickable(enabled = enabled, role = if (checked == null) Role.Button else Role.Checkbox, onClick = click)
        .sizeIn(minWidth = 48.dp, minHeight = 48.dp).padding(horizontal = 12.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        if (checked != null) {
            Box(Modifier.size(18.dp).border(1.dp, if (enabled) colors.text else colors.secondary, RoundedCornerShape(3.dp)), contentAlignment = Alignment.Center) {
                if (checked) Image(playerSymbols.getValue(PlayerSymbol.CHECK), null, Modifier.size(16.dp), alpha = if (enabled) 1f else .65f)
            }
            Spacer(Modifier.width(8.dp))
        }
        Label(visible, if (hideChildSemantics) Modifier.clearAndSetSemantics {} else Modifier, muted = !enabled)
    }
}

@Composable
private fun Sidebar(expanded: Boolean, status: String, toggle: () -> Unit, refresh: () -> Unit, navigate: (String) -> Unit) {
    val modifier = Modifier.fillMaxWidth().heightIn(max = if (expanded) 440.dp else 72.dp)
    val scroll = rememberScrollState()
    LaunchedEffect(expanded) { scroll.scrollTo(0) }
    Column(modifier.testTag("sidebar").background(LocalScreenroomColors.current.surface).verticalScroll(scroll).padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val links = listOf("Home" to "Home", "Search" to "Search", "Jellyfin profile" to "Jellyfin profile") + LocalCore.current.libraries.map { it.id to it.title }
        if (!expanded) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Action("Expand sidebar", visible = "☰", quiet = true, click = toggle)
            Row(Modifier.weight(1f).testTag("sidebar-links").horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                links.forEach { (id, name) -> Action(name, quiet = true, hideChildSemantics = true) { navigate(id) } }
            }
        } else {
            Action("Collapse sidebar", quiet = true, click = toggle)
            links.forEachIndexed { i, (id, name) ->
                if (i == 3) Label("Libraries", muted = true, size = 12)
                Action(name, Modifier.fillMaxWidth(), quiet = true, hideChildSemantics = true) { navigate(id) }
            }
            Action("Refresh", Modifier.fillMaxWidth(), click = refresh)
            if (status.isNotEmpty()) StatusLabel(status, size = 12)
        }
    }
}

@Composable
private fun Breadcrumbs(page: Page, returnSearch: (() -> Unit)?, navigate: (Page) -> Unit) {
    val catalog = LocalCore.current.catalog
    Row(Modifier.fillMaxWidth().testTag("breadcrumbs").horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
        Action("Home", quiet = true) { navigate(Page()) }
        if (page.screen != "browse") {
            BreadcrumbSeparator()
            Action(LocalCore.current.libraryTitle(page.library).ifBlank { "Libraries" }, quiet = true) { navigate(Page("browse", page.library)) }
        }
        val item = catalog.find { it.id == page.id }
        val parent = catalog.find { it.id == item?.parent }
        val grandparent = catalog.find { it.id == parent?.parent }
        (listOfNotNull(grandparent, parent) + if (page.screen == "search") listOfNotNull(item) else emptyList()).forEach { ancestor ->
            BreadcrumbSeparator()
            Action(ancestor.title, quiet = true) { navigate(Page("detail", page.library, ancestor.id)) }
        }
        if (returnSearch != null) { BreadcrumbSeparator(); Action("Search results", quiet = true, click = returnSearch) }
    }
}

@Composable
private fun BreadcrumbSeparator() = Label("›", Modifier.clearAndSetSemantics {}, muted = true)

@Composable
private fun Poster(item: Title, width: Dp, decorative: Boolean = false) {
    Box(Modifier.width(width).height(width * 1.5f).clip(RoundedCornerShape(10.dp)).semantics {
        if (!decorative && item.playbackAccessibility.isNotEmpty()) stateDescription = item.playbackAccessibility
    }) {
        val artwork = item.artwork
        if (artwork != null) ArtImage(artwork, Modifier.fillMaxSize()) else {
            Box(Modifier.fillMaxSize().background(LocalScreenroomColors.current.surface), contentAlignment = Alignment.Center) {
                Label("No poster", muted = true, size = 12)
            }
        }
        item.progress?.let { progress -> Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x55ffffff))) { Box(Modifier.fillMaxWidth(progress / 100f).fillMaxHeight().background(Color(0xffe9e9e9))) } }
        if (item.watched) {
            Canvas(Modifier.align(Alignment.TopEnd).padding(8.dp).size(26.dp)) {
                drawCircle(Color(0xee16251f))
                val ink = Color(0xffe3f4e9)
                drawLine(ink, Offset(size.width * .29f, size.height * .51f), Offset(size.width * .44f, size.height * .66f), 2.dp.toPx())
                drawLine(ink, Offset(size.width * .44f, size.height * .66f), Offset(size.width * .73f, size.height * .35f), 2.dp.toPx())
            }
        }
    }
}

private fun catalogItemTestTag(id: String): String = "screenroom_item_" +
    id.toByteArray(Charsets.UTF_8).joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }

@OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@Composable
private fun PosterCard(item: Title, width: Dp, modifier: Modifier = Modifier, seasonContext: Boolean = false, focusKey: String = item.id, open: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val labels = item.labels(seasonContext)
    Column(modifier.width(width).then(returnableTvFocus("item:$focusKey")).onFocusChanged { focused = it.isFocused }.border(if (focused) 2.dp else 0.dp, if (focused) LocalScreenroomColors.current.accent else Color.Transparent, RoundedCornerShape(10.dp))
        .testTag(catalogItemTestTag(item.id))
        .semantics { testTagsAsResourceId = true; contentDescription = item.accessibility(seasonContext) }.clickable(role = Role.Button, onClick = open), verticalArrangement = Arrangement.spacedBy(7.dp)) {
         Box(Modifier.clearAndSetSemantics {}) { Poster(item, width, decorative = true) }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically, modifier = Modifier.clearAndSetSemantics {}) {
            if (labels.primary.isNotEmpty()) Label(labels.primary, Modifier.weight(1f, fill = false))
            labels.number?.let { Label(it, muted = true, size = 12) }
        }
        Label(labels.subtitle, Modifier.clearAndSetSemantics {}, muted = true, size = 12)
    }
}

@Composable
private fun PosterGrid(items: List<Title>, tv: Boolean, entryFocus: Boolean = true, season: Title? = null, open: (Title) -> Unit) {
    val requester = remember { FocusRequester() }
    val returning = LocalFocusReturn.current?.target != null
    LaunchedEffect(items.isNotEmpty()) { if (tv && entryFocus && !returning && items.isNotEmpty()) requester.requestFocus() }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val columns = maxOf(1, ((maxWidth.value + 16) / (if (tv) 236 else 156)).toInt())
        val width = minOf(if (tv) 220.dp else 180.dp, (maxWidth - 16.dp * (columns - 1)) / columns)
        Column(verticalArrangement = Arrangement.spacedBy(24.dp)) {
            items.chunked(columns).forEach { row -> Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) { row.forEach { item -> key(item.id) {
                val shortEpisode = episodeSeasonContext(item.kind, item.parent, season?.kind, season?.id)
                PosterCard(item, width, if (item == items.first()) Modifier.focusRequester(requester) else Modifier, shortEpisode) { open(item) }
            } } } }
        }
    }
}

@Composable
private fun Detail(item: Title, tv: Boolean, play: (() -> Unit)? = null) {
    val info: @Composable () -> Unit = {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.widthIn(max = if (tv) 680.dp else 760.dp).testTag("title-details")) {
             Heading(item.title)
             Label(listOfNotNull(item.kind, item.year.takeIf { it > 0u }?.toString()).joinToString(" · "), muted = true, size = 12)
             val details = listOfNotNull(item.meta.takeIf { it.isNotBlank() }, item.date.takeIf { item.kind == "Episode" && it.isNotBlank() }?.let { "Aired $it" })
             if (details.isNotEmpty()) Label(details.joinToString(" · "), muted = true)
            ProviderInfo(item, tv)
            if (play != null && item.kind in setOf("Movie", "Episode")) Action("Play", Modifier.testTag("play-title"), click = play)
             if (item.overview.isNotBlank()) Label(item.overview)
        }
    }
    BoxWithConstraints(Modifier.widthIn(max = if (tv) 1280.dp else 1120.dp).fillMaxWidth().testTag("detail-header")) {
        if (maxWidth >= 640.dp) Row(horizontalArrangement = Arrangement.spacedBy(28.dp)) {
            Box(Modifier.testTag("detail-poster")) { Poster(item, if (tv) 140.dp else 200.dp) }
            Box(Modifier.weight(1f)) { info() }
        } else Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Box(Modifier.testTag("detail-poster")) { Poster(item, 160.dp) }; info()
        }
    }
    People("Cast", item.cast, tv)
    People("Crew", item.crew, tv)
}

@Composable
private fun SearchPanel(library: String, query: String, update: (String) -> Unit, types: Set<String>, setTypes: (Set<String>) -> Unit, methods: Methods, setMethods: (Methods) -> Unit, settings: Boolean, toggleSettings: () -> Unit, source: String, setSource: (String) -> Unit, tv: Boolean, open: (Title) -> Unit) {
    val store = LocalCore.current
    val capabilities = store.capabilities
    LaunchedEffect(capabilities?.sources, source) {
        val supported = capabilities?.allowedSource(source).orEmpty()
        if (supported.isNotEmpty() && supported != source) setSource(supported)
    }
    val libraryName = store.libraryTitle(library)
    val owner = LocalEntryRead.current
    val pages = owner.pages.get(owner.entry, listOf("search", query, library, types.toSet(), methods, source, store.requestScope(library), owner.epoch))
    val results = pages.records
    val scope = rememberCoroutineScope()
    val appendScope = remember(pages) { CoroutineScope(scope.coroutineContext + Job(scope.coroutineContext[Job])) }
    DisposableEffect(appendScope) { onDispose { appendScope.cancel() } }
    var searchStatus by pages::status
    val read: suspend (String) -> Pair<List<Title>, String> = { token ->
        val supportedSource = requireNotNull(store.capabilities) { "Search capabilities unavailable" }.allowedSource(source)
        check(supportedSource.isNotEmpty()) { "No search sources available" }
        val result = coreRequest { store.client.search(SearchRequest(query, store.libraryId(library), SearchTypes("Movie" in types, "Series" in types, "Episode" in types), SearchMethods(methods.titleOnly, methods.text, methods.fuzzy, methods.semantic), supportedSource, org.screenroom.core.Page(100u, token), store.requestScope(library).sourceId)) }
        searchStatus = if (result.degradationReason.isNotBlank())
            "Matching by meaning is unavailable. Results use the other search methods."
        else ""
        result.items.map { it.ui() } to result.nextPageToken
    }
    LaunchedEffect(pages) {
        if (query.isBlank() || pages.loaded) return@LaunchedEffect
        delay(350)
        pages.load(reset = true, read = read)
    }
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        var focused by remember { mutableStateOf(false) }
        BasicTextField(query, { update(it.take(capabilities?.maximumQueryLength?.coerceAtMost(Int.MAX_VALUE.toUInt())?.toInt() ?: 0)) }, Modifier.fillMaxWidth().heightIn(min = 52.dp).then(returnableTvFocus("search")).onFocusChanged { focused = it.isFocused }
            .border(if (focused) 2.dp else 1.dp, if (focused) LocalScreenroomColors.current.accent else Color(0x33ffffff), RoundedCornerShape(10.dp))
            .background(LocalScreenroomColors.current.surface, RoundedCornerShape(10.dp)).padding(14.dp).semantics { contentDescription = "Search $libraryName" }.testTag("search-query"), singleLine = true,
            textStyle = BodyStyle.copy(color = LocalScreenroomColors.current.text), cursorBrush = SolidColor(LocalScreenroomColors.current.text),
            decorationBox = { field ->
                Box {
                    if (query.isEmpty()) Label("Title", Modifier.clearAndSetSemantics {}, muted = true)
                    field()
                }
            })
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Action("Search settings", Modifier.semantics { stateDescription = if (settings) "Expanded" else "Collapsed" }, selected = settings, click = toggleSettings)
            if (query.isNotEmpty()) Action("Clear query") { update("") }
        }
        if (settings) Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Heading("Catalog source", small = true)
            capabilities?.sources?.forEach { id -> Choice(sourceLabel(id), source == id) { setSource(id) } }
            Label("This filter limits search results. It does not affect what you can play.", muted = true, size = 12)
            Heading("Title types", small = true)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                capabilities?.types?.forEach { kind ->
                    val name = when (kind) { "Movie" -> "Movies"; "Series" -> "Shows"; "Episode" -> "Episodes"; else -> kind }
                    Choice(name, kind in types, !(kind in types && types.size == 1)) { setTypes(if (kind in types) types - kind else types + kind) }
                }
            }
            Heading("Search methods", small = true); Label("Keep at least one method selected.", muted = true, size = 12)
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
        if (query.isBlank()) Label("Enter a title to search $libraryName.", muted = true)
        else {
            if (pages.loaded && searchStatus.isNotEmpty()) StatusLabel(searchStatus)
            Column(Modifier.testTag("search-results"), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                PosterGrid(results, tv, entryFocus = false, open = open)
                PageContinuation(pages, "results", emptyMessage = "No matches in $libraryName. Try another search.", firstLoading = "Searching titles…") {
                    appendScope.launch { pages.load(read = read) }
                }
            }
        }
    }
}

@Composable
private fun Choice(name: String, checked: Boolean, enabled: Boolean = true, click: () -> Unit) {
    Action(name, enabled = enabled, checked = checked, hideChildSemantics = true, click = click)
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
    Heading("Jellyfin profile")
     Label("Choose the Jellyfin profile that saves your watch progress. This does not sign you in.", muted = true)
     if (busy) StatusLabel(if (changing) "Updating profile…" else "Loading Jellyfin profiles…")
    if (error.isNotEmpty()) {
         StatusLabel(error, muted = false)
         Action(if (changing) "Check profile" else "Retry", enabled = !busy) { scope.launch { load() } }
    }
     if (status.isNotEmpty()) StatusLabel(status)
    if (sources.isNotEmpty()) {
         Heading("Jellyfin server", small = true)
        sources.forEach { entry -> Choice(entry.displayName, entry.id == source, !busy) { scope.launch { load(entry.id) } } }
         Label("Current profile: " + if (!known) "Unknown" else if (link == null) "None linked" else profiles.firstOrNull { it.id == link?.jellyfinUserId }?.displayName ?: "Linked profile is no longer available")
        Heading("Profile", small = true)
        profiles.forEach { entry -> Choice(entry.displayName, entry.id == selected, !busy && known) { selected = entry.id } }
        if (known && profiles.isEmpty()) Label("No enabled profiles are available.")
         Action("Save profile", enabled = !busy && known && profiles.any { it.id == selected }) { change(selected) }
         Action("Unlink profile", enabled = !busy && known && link != null) { change(null) }
     } else if (!busy && error.isEmpty()) Label("No Jellyfin servers are available.")
}

@Composable
private fun ArtImage(art: Art, modifier: Modifier) {
    val store = LocalCore.current
    val bitmap by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, art.url) {
        value = null
        store.readRefresh.repeatOnRefresh {
            if (value == null) {
                try { value = store.artworkRequests.load(art.url) }
                catch (e: CancellationException) { throw e } catch (_: Exception) { value = null }
            }
        }
    }
    if (bitmap != null) Image(bitmap!!, art.label, modifier.clip(RoundedCornerShape(10.dp)).testTag("art-ready"), contentScale = if (art.kind == "logo") ContentScale.Fit else ContentScale.Crop)
    else Box(modifier.background(LocalScreenroomColors.current.surface).semantics { contentDescription = "Artwork unavailable: ${art.label}" }, contentAlignment = Alignment.Center) { Label("Artwork unavailable", muted = true, size = 12) }
}

@Composable
private fun ProviderInfo(item: Title, tv: Boolean) {
    var info by rememberSaveable(item.id) { mutableStateOf(false) }
    val rating = ratingPresentation(item.record.rating, item.record.metadataRetrievedAt)
    val entryFocus = remember { FocusRequester() }
    val returning = LocalFocusReturn.current?.target != null
    LaunchedEffect(item.id) { if (tv && !returning) entryFocus.requestFocus() }
    val score = rating.score
    val handler = LocalUriHandler.current
    var linkError by remember(item.id) { mutableStateOf(false) }
    val references = item.record.providerReferences.map { it to it.presentation(item.record.rating, score) }
    val firstLink = references.indexOfFirst { (_, presentation) -> presentation.url != null }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        references.forEachIndexed { index, (provider, presentation) ->
            val url = presentation.url
            if (url != null) Action("Open ${presentation.label}", if (index == firstLink) Modifier.focusRequester(entryFocus) else Modifier, visible = presentation.label) {
                try { handler.openUri(url) } catch (_: Exception) { linkError = true }
            } else if (item.record.rating?.provider?.equals(provider.provider, true) == true) Label(presentation.label, muted = true)
        }
        item.record.rating?.let { value -> if (item.record.providerReferences.none { it.provider.equals(value.provider, true) }) Label("${value.provider} · $score") }
        Action("Rating and sources", (if (firstLink < 0) Modifier.focusRequester(entryFocus) else Modifier).semantics { stateDescription = if (info) "Expanded" else "Collapsed" }, selected = info, quiet = true) { info = !info }
    }
    if (linkError) StatusLabel("No app can open this link.", muted = false)
    if (info) Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Label(rating.disclosure, muted = true, size = 12)
        references.forEach { (reference, presentation) ->
            val details = listOfNotNull(reference.provider, providerStatus(reference.status), "No link".takeIf { presentation.url == null })
            Label(details.joinToString(" · "), muted = true, size = 12)
        }
        Label("These listings do not indicate where you can watch this title.", muted = true, size = 12)
        if (item.record.rating != null) Label(metadataDate(item.record.metadataRetrievedAt), muted = true, size = 12)
        item.record.runtime?.let { runtime -> Label(runtime.display, muted = true, size = 12) }
    }
}

@Composable
private fun People(title: String, people: List<Person>, tv: Boolean) {
    Column(Modifier.fillMaxWidth().testTag("people-$title"), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Heading(title, small = true)
        if (people.isEmpty()) Label("No ${title.lowercase()} credits listed.", muted = true)
        else BoxWithConstraints(Modifier.fillMaxWidth()) {
            val width = if (tv) 90.dp else if (maxWidth >= 640.dp) 140.dp else 128.dp
            FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
                people.forEach { person -> Column(Modifier.width(width), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (person.art != null) ArtImage(person.art, Modifier.size(width))
                    else Box(Modifier.size(width).background(LocalScreenroomColors.current.surface, RoundedCornerShape(10.dp)).clearAndSetSemantics {}, contentAlignment = Alignment.Center) { Label(person.name.split(' ').take(2).joinToString("") { it.take(1) }, size = 28) }
                    Label(person.name, Modifier.heightIn(min = 38.dp), size = 13)
                    Label(person.role, Modifier.heightIn(min = 36.dp), muted = true, size = 12)
                    if (person.art?.kind == "character still") Label("Character still", muted = true, size = 12)
                } }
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
    ItemPages(listOf("children", item.id, store.requestScope(library)), reload, tv, entryFocus = false, season = item, read = { token ->
        coreRequest { store.client.listChildren(item.id, org.screenroom.core.Page(100u, token), store.requestScope(library)) }
            .let { it.items.map { child -> child.ui() } to it.nextPageToken }
    }, open = open)
}

@Composable
private fun ItemPages(identity: Any, reload: Int, tv: Boolean, entryFocus: Boolean = true, season: Title? = null,
    read: suspend (String) -> Pair<List<Title>, String>, open: (Title) -> Unit) {
    val owner = LocalEntryRead.current
    val state = owner.pages.get(owner.entry, listOf(identity, owner.epoch, reload))
    val scope = rememberCoroutineScope()
    val appendScope = remember(state) { CoroutineScope(scope.coroutineContext + Job(scope.coroutineContext[Job])) }
    DisposableEffect(appendScope) { onDispose { appendScope.cancel() } }
    LaunchedEffect(state) { if (!state.loaded) state.load(reset = true, read = read) }
    PosterGrid(state.records, tv, entryFocus = entryFocus, season = season, open = open)
    val noun = when (season?.kind) { "Series" -> "seasons"; "Season" -> "episodes"; else -> "titles" }
    PageContinuation(state, noun, emptyMessage = "No $noun found.") { appendScope.launch { state.load(read = read) } }
}

@Composable
private fun PageContinuation(state: IncrementalPages<Title>, noun: String, emptyMessage: String, firstLoading: String = "Loading $noun…", load: () -> Unit) {
    val message = when {
        state.failure != null -> if (state.records.isEmpty()) "Could not load $noun." else "Could not load more $noun."
        !state.loaded -> firstLoading
        state.busy -> "Loading more $noun…"
        state.records.isEmpty() -> emptyMessage
        else -> null
    }
    message?.let { StatusLabel(it, muted = state.failure == null) }
    if (state.failure != null || state.token.isNotEmpty()) Action(
        if (state.failure == null) "Load more" else "Retry loading $noun",
        visible = if (state.failure == null) "Load more" else "Retry",
        enabled = !state.busy, click = load)
}

@Composable
fun PageReadError(message: String, retryLabel: String, retry: () -> Unit) {
    PageReadError(message, retryLabel, retryLabel, retry)
}

@Composable
private fun PageReadError(message: String, retryLabel: String, actionDescription: String, retry: () -> Unit) {
    StatusLabel(message, muted = false)
    Action(actionDescription, visible = retryLabel, click = retry)
}

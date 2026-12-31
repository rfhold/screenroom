# Apple apps

The iOS, iPadOS, macOS, and tvOS apps share native SwiftUI views and an isolated dark theme.
`Sources/Home/Catalog.swift` adapts Rust UniFFI domain records for presentation.
The Rust client core owns Browse, Catalog, Search, User, and artwork requests to the
[persistent local backend](../../docs/client-api.md). Home rows, library membership, hierarchy, credits,
and search results come from that API. Item grids show the first page, with up to 100 items, then offer Load more.
Continuation errors retain current items and the retry token. Appends preserve API order and deduplicate stable IDs.
tvOS keeps version-1 settings in UserDefaults. iOS and macOS write JSON atomically in Application Support and migrate UserDefaults when the file is absent.
If storage fails, current choices remain active. Open **Settings** to see the warning and save the current choices again.
There is no global attribution or technical-credit footer, footer-only request, or artwork inventory request.
Backend CatalogInfo, artwork credits, provenance, and rights APIs remain available; no provider-credit UI is required.
Item details and people omit per-item rights, provenance, artwork creators, licenses, and crop notices.
All visible artwork bytes load through the core with explicit loading and failure states.
An eight-request FIFO queue shares concurrent URL requests and retains a bounded byte cache. Cancellation releases queued or active work.
The app bundles app icons, navigation glyphs, and TMDB and IMDb link logos. The core supplies catalog data, media references, and portraits.
Movie and episode details offer native AVPlayer/AVKit playback through the shared client's public playback API.
The apps check the server’s sign-in mode before loading personal data. In local mode, select a user or create an account with the administrator claim code or an invitation.
For passkey or OIDC sign-in, choose **Get a device code**. Scan the QR code or enter the code at the address on screen.
Confirm the code in your browser within five minutes. You can also enter it in **Settings → Profile → Approve device** on another device.
The app creates the QR code locally. It contains the server’s sign-in address and the device code in a URL fragment.
After the server confirms your account, Screenroom saves one login in this device’s Keychain.
It contains your user ID and session token for the selected server. The app supports one window per device.
At launch, Screenroom checks that account with the server before it opens the catalog.
If the check fails, select **Retry** or **Sign out**. An expired or revoked session requires a fresh sign-in.
Sign out from **Profile** to switch accounts or servers. This disables automatic sign-in even if the server is offline.
If Keychain cannot save the login, the app shows a warning and keeps the current session in memory.
The app talks to Screenroom through the shared client. Server administrators can assign Jellyfin profiles under **Administration**. With household history selected, the **Profile** link applies to the household.

## Core and development endpoint

The [wire contract](../../docs/client-api.md) places catalog RPCs in `screenroom.catalog.v1` and UserService in `screenroom.user.v1`.
The app starts with an anonymous UniFFI client for sign-in. Only a server-issued session opens the catalog. Source/library scope accompanies each scoped read.

Run `xcodegen generate` from `apps/apple/`. Its preparation hook builds missing or stale
bindings and the eight-architecture XCFramework with `scripts/build-client-core.sh apple`
at the repository root. This requires the Rust/Apple toolchains documented in the API guide.
Generated Swift and the XCFramework are referenced directly under ignored `target/client-core/`;
do not copy or commit them into the app. The preparation cache hashes source and dependency inputs,
profile and target options, resolved active/nightly toolchains, Xcode/compiler/SDK identities,
and generated products. Changed inputs or replaced products trigger preparation again.

For manual runs, use an approved persistent instance from the [backend guide](../../docs/backend.md#persistent-local-instance).
First launch asks for a Screenroom server. Enter a host, optionally with a port, or an HTTPS origin.
The app remembers the selected address. To switch or remove servers, choose the address on the sign-in screen.
From **Settings → Profile → Servers**, confirm sign-out to open that same list. Each server has separate account preferences.
Set the `SCREENROOM_API_ENDPOINT` environment variable to pin the server without changing the saved list.
The launch arguments `--SCREENROOM_API_ENDPOINT <origin>` take precedence over the environment variable.
Local sign-in requires choosing a listed account or registering. The app accepts no user ID from launch arguments or environment variables. A sign-in failure keeps the catalog closed.
Web setup owns provider credentials and initial connection configuration. Native clients consume the public core only.
`SCREENROOM_E2E_SETTINGS_NAMESPACE` isolates local settings files, not backend users.
Either a launch endpoint override or a test namespace disables all login Keychain access.
The catalog client allows 15 seconds per request. The profile client allows five seconds. Before core construction, Swift validates the endpoint:
Debug permits HTTP only for localhost, 127.0.0.1, and ::1; Release requires HTTPS.
Credentials, query strings, fragments, and non-root paths are rejected. Invalid configuration
shows an error instead of constructing a network client. This check applies to Rust sockets,
independently of ATS. macOS also enables sandbox client networking.
Run `bash apps/apple/scripts/test-endpoint-policy.sh` from the repository root to test both policies
without launching the Mac GUI.

## Interface

Home uses the same poster size for Continue watching and other poster rows. Choose **Menu** or **Libraries** to expand the sidebar. Compact views put Home, Search, Libraries and Settings in a bottom bar.
Cream dots mark the active destination and focus. An outline marks focused artwork. Blue dots show progress.
**Movies**, **Shows** and **Collections** filter the top-level catalog by title type. Use **Load more** to check additional pages.
**Libraries** lists the server libraries and available sync status. Choose a library to browse its titles. Series open seasons, then episodes.
On tvOS, opening a season starts at the top with focus on the synopsis, or on Back if the synopsis is empty.
Opening an episode directly puts focus on Play or Resume. The episode row stays in place when you switch between the season and episode details.
**Settings → Household** lists members. Administrators can invite members and manage roles. **Profile** switches between personal and shared history. Switching history reloads the catalog.
**Settings → Playback** applies device preferences first, then personal and household defaults. Leave a field blank to inherit a value.
Select a device in **Settings → Devices** to see its playback and access controls.
On a movie or episode, select the TV button. Choose a device from the menu to start playback there.
Playback controls include pause, resume, seek and stop with an optional message. **History** lists recent activity available to your account.
If a remote stop or title change fails to confirm the final position or server cleanup, the player stays open. Use **Playback settings → Retry Stop**, then request the new title again.
Detail pages show server artwork, cast/crew roles and portraits, provider references, and rating snapshots.
Provider identity, status, links, rating scale, vote counts, palette, and metadata dates come from server records.
Missing vote counts remain distinct from zero votes. Missing colors use a neutral placeholder palette.
The detail header uses two columns at 640 logical points of available content width.
Narrow layouts place a smaller poster beside the title, with actions and synopsis below. Tablet and desktop posters use 200×300, and TV posters use 240×360.
The header shows TMDB and IMDb links for valid HTTPS title URLs. Select a logo to open the browser.
On tvOS, select a logo to show a QR code and the URL. The app creates the code locally.
Crew and Cast each occupy one horizontal row. Use the arrows or scroll to see more people.
Each portrait includes the name and role. Initials stand in for absent portraits. Character stills retain their labels.
Select a person to see their titles in the same library. Type a title to narrow the results.
Remove the person chip to clear the filter. Back returns to the previous search or detail page.
Episode cards show the series name and muted `S05:E09`, with the episode title below.
Explicit season children show `E09` instead. Missing numbering context uses Episode without invented numbers.
Groups of filled or hollow dots indicate watched or unwatched titles. Unknown status leaves the corner empty.
The eye button changes watched status. For a group, confirm the title count first. The button reports failures and partial updates.
Season and episode rows appear above the credits. Select an episode to see its details while the other episodes stay available.
Select **Season overview** at the start of the row to return to the season. Playback progress remains separate from watched status.
Back and breadcrumb buttons return to the originating library, home, or search context.
Bounded in-memory restoration retains scroll targets and focus for 64 library/query/filter/hierarchy contexts.
Entry-owned snapshots retain result prefixes, pagination tokens, continuation errors, and search context for up to 16 entries and 10,000 records.
Back restores those snapshots before scroll and focus; refresh, profile changes, source changes, and new clients discard stale snapshots.

**Settings** includes Profile, search preferences and Jellyfin settings. Narrow screens stack these sections.
**Linked** marks the current Jellyfin profile. Selecting another profile reveals **Link profile** without changing the link. **Unlink profile** removes an existing link.
After one write, the app invalidates reads and checks server state. Retry only reloads that state; it never repeats an ambiguous write.
Unavailable linked profiles remain distinct from an unlinked account. A change in the server’s profile revision resets the catalog and device activity on the next account refresh.
Continue Watching errors show a sanitized row message and Retry; other rows remain available.

Search offers **All**, **Titles**, and **People**. All shows separate pages of people and titles.
The library applies to both. Catalog, media type, and search method filters apply to ordinary title searches.
Search opens on the query field. Submitting a query moves to a matching title or person when results arrive.
Search uses stable server library and person IDs and waits 350 ms after query edits. Local settings supply selected types.
The server specifies the catalog choices, media types, search methods, and maximum query length.
Open **Filters** to change the library, catalog or media types. Search methods include **Keyword match**, **Similar spellings**, **Search by meaning**, and **Title only**.
The search field and **Clear search** remain outside **Filters**.
The catalog filter narrows the search without opening a live provider connection.
If **Search by meaning** is unavailable, Search shows a notice and uses the other selected methods.
Keep at least one media type selected. Keep **Keyword match** or **Similar spellings** selected.
**Title only** disables **Search by meaning**. When you turn **Title only** off, **Search by meaning** stays unselected.
The sidebar's Search action starts a fresh search, even from an existing search:
it clears the query, restores All catalogs and all methods, turns Title only off, and closes Filters.
Selected item types persist in local settings. Detail breadcrumbs and Back preserve the active
query, catalog filter, item types, methods, title-only state, and library scope instead.
Home uses All libraries, so search from Home covers every library. Search from a library retains
that library's scope, and its Back button restores the prior hierarchy. Other search state remains in memory.
Catalog search has no subtitle preference. Playback exposes gateway track choices and Subtitles Off.
Old settings files ignore the obsolete catalog subtitle field.
The shared core normalizes a saved `tmdb` provider preference to `all` and preserves unrelated valid settings.
Library IDs are opaque and imply no icon or media type, even for literal `movies` or `tv` values.
Refresh invalidates core reads and reloads active catalog, search, and artwork tasks.
The status reports success or failure only after the active catalog/search request completes.
On tvOS, sidebar destinations use separate selected and focused
appearances. Refresh remains below the library navigation, which can scroll. Expansion pushes the content.

## Native playback

**Play** and **Resume** create an in-memory session with the current source/library scope and live Jellyfin resume policy. For partial progress, **Start over** requests the beginning.
In **Playback settings → Video size**, choose **Fit** for the entire frame, **Fill** to crop to the screen, or **Zoom** from 1.1× to 1.5× to trim borders encoded into the video. Fit resets the crop. These choices affect only the current player.
Playback starts as soon as the video is ready. Dots indicate loading. During playback, idle controls fade even after remote navigation.
tvOS and iOS keep the display awake during active playback. Pause, failure, backgrounding and exit restore the previous idle timer setting.
Restored catalog navigation never starts playback.
AVKit receives gateway media URLs, not Jellyfin URLs or provider credentials.
The app advertises H.264/AAC MP4, native HLS, and WebVTT support.
Plain WebVTT captions use gateway bytes and the logical media timeline.
Custom WebVTT styles and cue placement are not reproduced.
Gateway track changes support audio, subtitles, burn-in choices, and explicit Off.
Unavailable tracks remain disabled. A compatible transport request remains explicit.

Controls expose Play/Pause, backward and forward seek, mute, volume, track choices, session checks, and Stop.
Skip controls move ten seconds. On tvOS, select the timeline and swipe to preview, then press Select to seek or Back to cancel.
iOS and macOS expose an absolute-position scrubber and fullscreen controls.
iOS expands the same video view to the screen edges and hides system overlays. macOS uses native window fullscreen. tvOS occupies the screen.
Compact touch screens put playback and seek controls in the center. Larger screens put them below the timeline.
The dotted timeline shows elapsed time and a coral playhead. The native slider supports touch, keyboard, and VoiceOver input.
Reduce Motion stops the animated dots on placeholders and status indicators.
The tvOS remote Play/Pause command uses the same report-aware playback toggle as the onscreen control.
During preparation, either control can pause or resume autoplay. The player shows **Autoplay paused** while it prepares the video.
If you pause during startup, the app keeps the prepared session alive with heartbeats and waits for Play to report the start.
If the report already left the device, the app waits for confirmation before it reports Pause. The video stays paused.
The app loads selected WebVTT subtitles in parallel with the initial seek.
On tvOS, a playback error directs focus to **Back to details** when no menu is open.
During preparation or after an error, Back returns to details as soon as the player detaches the video.
Presentation transitions preserve the player, session, and event sequence without new playback requests.
The app applies transport offsets once; a seek before the transport origin requests a new gateway timeline.
Events preserve sequence order even for backward seeks.
Active sessions send heartbeats every 15 seconds after the first Play.
An ambiguous personal report blocks later personal reports; a read-only session check never repeats a start.
Preparation, transport, and Stop retries retain the exact request body and mutation UUID in memory.
After a temporary network failure, the player tries to reload the same video once at the last known position.
It preserves pause state. The reload sends no new playback request or watch progress report.
If the problem persists, open **Playback settings** to check status or try compatible playback when available.
If you exit during preparation, the app still handles the server response and stops a late session at its start position.
Without a known position, the app leaves cleanup to lease expiry to protect watch progress.
Exit, unmount, profile change, or an inactive/background scene transition detaches media and freezes the final Stop position.
Foreground activation does not resume the stopped owner; return to details and press Play for a new session.
Fullscreen presentation alone preserves the session; real scene deactivation still stops playback.
The app offers no background playback or Picture in Picture.
Live provider acceptance requires separate device tests.

After core preparation, run isolated playback lifecycle tests without a backend or GUI:

```sh
bash apps/apple/scripts/test-native-playback.sh
python3 apps/apple/Tests/single_scene_check.py
SCREENROOM_CORE_PREPARED=1 SCREENROOM_STATE_LOCAL_TESTS_ONLY=1 bash apps/apple/scripts/test-catalog-state.sh
```

## E2E tests

Use Xcode with the required simulator runtimes and XcodeGen 2.44.1 or newer.
Install GNU coreutils and jq with `brew install coreutils jq`.
The runner requires Node.js, Bash 3.2 or newer, and GNU `timeout` or `gtimeout` on `PATH`.
The runner requires the shared descriptor-backed backend and verifies real readiness and instance identity.
It never starts or stops an API server. `SCREENROOM_API_ENDPOINT` must match the descriptor origin and endpoint alias.
Each test injects that endpoint and an isolated local settings namespace. The runner uses `SCREENROOM_USER_ID` to choose the fixture account through the `signin.user.<account UUID>` button after each launch. Profile tests require an administrator.
Regression tests request one-item pages
with `SCREENROOM_API_PAGE_SIZE=1` to exercise continuation handling. Startup, server output,
readiness, and cleanup logs live in the run directory.
The regression and all categories also execute headless catalog-state and endpoint-policy regressions before platform tests. They cover delayed/failed
detail transitions, nullable vote counts, variant provider/scale/palette/capability records, and one-item API pages.
The real-source headless checks traverse discovered libraries and decode published artwork natively when present. Empty catalogs require no branding or notices. `SCREENROOM_STATE_LOCAL_TESTS_ONLY=1` runs the isolated state/persistence checks without server requests; it does not claim real-source integration coverage.
The headless endpoint-policy check requires no server or GUI.
Run these commands from the repository root:

```sh
bash apps/apple/scripts/e2e.sh       # iOS, iPadOS, and tvOS
E2E_MACOS=1 bash apps/apple/scripts/e2e.sh  # All four Apple profiles
bash apps/apple/scripts/e2e.sh ios
bash apps/apple/scripts/e2e.sh ipad
bash apps/apple/scripts/e2e.sh tvos
bash apps/apple/scripts/e2e.sh macos
```

macOS XCUITest requires fresh user approval and `SCREENROOM_MACOS_GUI_READY=1` because it uses the desktop.
After approval, prefix a macOS command with that readiness variable. The explicit `macos` profile runs only macOS,
even when `E2E_MACOS` is unset or `0`. For default/all runs, `E2E_MACOS=1` adds macOS;
unset or `0` leaves it disabled. Other values fail before generation, builds, or tests.
The root runner uses the same setting: `E2E_MACOS=1 bash scripts/e2e.sh apple` runs all four profiles.

### Categories

`E2E_CATEGORY` selects exact Xcode test methods. Standalone runs default to `all`.
Unknown or empty categories fail before server startup, preparation, or builds.

| Category | Tests | Successful screenshots |
| --- | --- | --- |
| `happy-path` | `testHappyPathShowcase`: five flows using a discovered library/item and 24-item pages. Requires indexed real content. | Five per profile. |
| `retry` | `testCoreUnavailableAndRetry`: unavailable endpoint, failed Retry without fallback, then healthy-endpoint app relaunch. | None. |
| `regression` | `testHomeCatalogAndNavigation`, `testFreshSearchAndHomeScope`, `testSearchPaginationAndPreferencesRoundTrip`, `testProfileSettingsNavigation`; tvOS also runs `testSidebarRemoteControls`. Includes headless catalog-state and endpoint-policy checks. | None. |
| `all` | Every category, without duplicate success attachments. | Five per profile. |

For screenshot-only checks, use `E2E_CATEGORY=happy-path bash apps/apple/scripts/e2e.sh all`.
The Settings test requires an eligible Jellyfin profile. With a second profile it selects a different candidate and checks that the existing link remains intact. It never activates Link or Unlink.
Use `E2E_CATEGORY=retry` or `E2E_CATEGORY=regression` with the same command for separate checks.
The root showcase exporter defaults to `happy-path`; ordinary root checks default to `all`.
`scripts/test-category.sh` owns the method mapping. Add future categories there and document their coverage here.
Every category retains core-product fingerprint verification before Xcode generation.
`bash apps/apple/scripts/test-category-contract.sh` checks category defaults, exact mappings, early rejection,
and capture preservation with poisoned build, device, and network commands.

The runner selects an available simulator for each device family and prefers a booted simulator.
It never selects a physical device.
To select an exact simulator, use these optional environment variables:

```sh
E2E_IOS_DESTINATION='platform=iOS Simulator,id=<IPHONE_UUID>' bash apps/apple/scripts/e2e.sh ios
E2E_IPAD_DESTINATION='platform=iOS Simulator,id=<IPAD_UUID>' bash apps/apple/scripts/e2e.sh ipad
E2E_TVOS_DESTINATION='platform=tvOS Simulator,id=<APPLE_TV_UUID>' bash apps/apple/scripts/e2e.sh tvos
```

Use `xcrun simctl list devices available` to find simulator UUIDs.
Overrides require the exact destination format above and an available simulator from the correct family.
The macOS destination is `platform=macOS`.

Each profile uses one `xcodebuild test` command to build and launch the real app through XCUITest.
Before attachment export or PASS, the runner checks actual xcresult method identities and summary counts against every selected method.
Zero, partial, duplicate, unexpected, skipped, or failed methods fail the gate, regardless of Xcode's exit status.
Each profile retains the tests/summary JSON and `test-verification.json` evidence.
Simulator tests disable code signing; macOS tests use local ad-hoc signatures without a developer account.
The runner disables parallel tests, retains booted simulators, and does not change host permissions.
Xcode limits each test to 120 seconds and destination discovery to 60 seconds.
GNU timeout limits core preparation to 1200 seconds, each build/test command to 480 seconds,
generation and export to 60 seconds, and simulator discovery to 30 seconds.
Each deadline permits ten seconds before a forced stop.

`E2ETests/HomeE2ETests.swift` checks Home, sidebar geometry, discovered library/item navigation, details without playback, breadcrumbs and title search without fixed counts. Real-data journeys fail explicitly if their library/item prerequisites are absent. Hierarchy regression also requires an indexed series with a season and episode. Isolated state tests retain cancellation, pagination, nullable ratings/watched state, profile-generation guards and context replacement coverage.
Sidebar and breadcrumb controls use explicit symbols and bounded focus backgrounds without inherited glass rendering.
On macOS, the test checks accessibility values when a static-text label is empty.
The happy-path test captures exactly one successful attachment per showcase flow after its UI assertions:

| Attachment | State |
| --- | --- |
| `home-success` | Home with the first catalog row. |
| `sidebar-success` | Expanded sidebar with library choices and Refresh, without subtitle controls or attribution footers. |
| `library-success` | Discovered library with the sidebar collapsed. |
| `search-success` | Title search for the discovered item within that library. |
| `detail-success` | Discovered item details without playback controls. |

The iPhone and iPad tests submit Return to dismiss the keyboard before the search capture and assert its absence.
These captures alone do not establish a successful suite.
macOS captures only the app window; simulators capture the app screen.
Tests use the real app, native Rust core, and configured persistent backend, not replacement screens or bundled catalogs.
These smoke checks do not cover every search combination, text size, or device size.
The journeys use titles and IDs observed in the real UI rather than product demo records. `testFreshSearchAndHomeScope` checks All libraries scope after Home.
`testSearchPaginationAndPreferencesRoundTrip` checks absent subtitle controls across relaunches, Refresh, and a real-data navigation journey.
Local state tests cover settings persistence separately. `testCoreUnavailableAndRetry` uses a closed
local endpoint and checks honest error/retry behavior without catalog fallback. It then restores the configured healthy endpoint
and relaunches the same app to check Home and server artwork. It never restarts the shared backend or proves in-process recovery.
The tvOS test uses remote directional focus and Select for navigation and options, plus native text entry for the search capture.
`testSidebarRemoteControls` additionally checks Refresh, absent subtitle controls, and directional focus return without a destination change.
After text entry, the tvOS test dismisses the native keyboard with Menu before the capture.
Inspect narrow layouts and tvOS focus separately; SwiftUI buttons and text fields retain native
keyboard and remote interaction.

macOS XCUITest requires an interactive desktop session and host automation/accessibility approval.
If macOS denies access or displays a permission prompt, report the test as unverified.
Do not change permission databases or approve permissions automatically.

## Artifacts and reuse

Each invocation creates a unique directory under ignored `build/e2e/runs/`.
It contains `generate.log` and a directory for each profile.
Each profile stores `test.log`, `Home.xcresult`, `export.log`, and screenshot attachments.
The runner exports a profile's screenshots only after its entire test suite passes.
Unique run directories prevent stale captures from a previous run.
Inspect the result bundle and exported PNGs separately; build success alone does not establish E2E success.

The root `bash scripts/e2e.sh --update-showcase apple` command supplies a persistent absolute `E2E_APPLE_RUN_DIR`.
The default path is `apps/apple/build/e2e/runs/showcase-XXXXXX/run`; the root runner prints the resolved path.
A caller override requires an absolute, new directory with a parent that exists.
The Apple runner requires that directory not already exist.
The root runner reads that exact run's attachment manifests and requires one non-failure PNG per flow and selected profile.
It preserves the `home-success` attachment contract and also requires `sidebar-success`, `library-success`, `search-success`, and `detail-success`.
Default showcase updates export iOS, iPadOS, and tvOS. They preserve the current macOS images.
Use `E2E_MACOS=1 bash scripts/e2e.sh --update-showcase apple` to require all five current-run captures from all four profiles.
It updates the website only after all selected suites and captures pass.
The root runner removes only its separate temporary screenshot-copy stage on exit; Apple logs and result bundles persist.

The runner reuses the XcodeGen cache and per-scheme DerivedData under `build/e2e/cache/`.
iPhone and iPad tests share `build/e2e/cache/iOS/`; tvOS and macOS use `tvOS/` and `macOS/`.
Each rerun checks source changes and rebuilds the affected targets.
Do not run concurrent invocations against the same scheme cache.

To export attachments again:

```sh
xcrun xcresulttool export attachments --path apps/apple/build/e2e/runs/<RUN>/<PROFILE>/Home.xcresult --output-path apps/apple/build/e2e/runs/<RUN>/<PROFILE>/screenshots
```

The export creates PNGs and a `manifest.json` that maps attachments to tests.
Inspect the screenshot visually after the assertions pass.
Keep generated `Screenroom.xcodeproj`, results, and captures out of source control.
Edit `project.yml` to change targets or schemes; preserve the icon resources.

# Screenroom for Linux

A native GTK4/libadwaita catalog interface, independent of the root Rust workspace.
The Rust client core retrieves configured real catalog data, search results, and artwork through the persistent backend.
The shell embeds a GStreamer player and uses gateway media URLs only.
The shared core handles account RPCs. The app never contacts providers directly.
The [wire contract](../../docs/client-api.md) places catalog RPCs in `screenroom.catalog.v1` and UserService in `screenroom.user.v1`.
The app waits for your first server choice before it makes requests. The shared core binds each session to that server. Scoped requests preserve source/library context through details and continuation pages.

## Servers

Enter a Screenroom hostname, IP address or HTTPS origin. Include the port if necessary, for example `media.example.org:8443`. Choose **Connect**. The app remembers this choice and checks your saved login next time. It never tries another address automatically.

At sign-in, **Servers** lets you add, select or remove addresses. To replace an address, add the new one and remove the old one. If you remove the active server, choose another address to continue. From **Settings** → **Account** → **Servers**, confirm sign-out first. The app ends playback and signs out on the old server before you switch.

## Interface

- Home uses the same poster size and spacing for every row, including **Continue watching**. Posters show playback progress when available.
- If a Home row fails, **Retry Home** reloads all Home rows. The other rows stay usable.
- Open Settings from either sidebar layout. Server administrators can choose a Jellyfin profile for their current history or assign a profile to another account. Left focuses Back. Back or Escape returns to the catalog.
- If the profile list fails to load, choose **Retry loading profiles**.
- If Screenroom cannot confirm a change, **Check linked profile** reads the current link without a new write. Confirmed or reconciled changes refresh Home.
- Profile tasks end when the panel departs. Later reads reconcile uncertain writes; profile reads never invalidate the catalog client's requests.
- The sidebar expands within the layout and stays available across Home, libraries, search, and details.
- Movies, Shows and Collections filter catalog pages by server-supplied kinds. Collection membership is unavailable in this API. Libraries lists the available libraries and their reported sync status.
- Season and episode rows precede cast and crew. Selecting an episode keeps its siblings in place. The first card returns to the season overview. Use the watched button to change status; multi-item updates require confirmation.
- Title details place the poster beside the summary and synopsis. Below 600 logical content pixels, the header stacks. Valid TMDB and IMDb links open in the system browser. If the browser cannot open the link, scan the locally generated QR code on your phone. Ratings and release dates appear inline when available.
- Scroll Crew and Cast separately. Select a portrait to see titles with that person in the current library. Initials stand in for missing portraits.
- Movie and episode details show **Resume** for partial progress, or **Play** otherwise. Both request the current resume position. **Start over** appears beside **Resume** and starts at zero.
- General episode cards show the series, a muted season/episode number, and the episode title. Season rows show the episode number and title.
- Portrait rows show names and roles and identify character stills.
- The provider row uses server identities, statuses and URLs. Rating and snapshot information appears inline.
- Clickable breadcrumbs return to libraries, series, seasons, or search results.
- Search offers **All**, **Titles**, and **People**. Choosing a person opens their titles with a removable name chip. Type to narrow those titles or clear the text to see them all. Back restores the previous query, filters, loaded pages, and focus.
- Arrow keys, Enter and Back reach every screen. Focus shows as a warm outline, and scrolling glides to it. The wheel and touchpad scroll without moving focus.
- A page chosen by key closes the expanded sidebar; a page chosen by pointer leaves it open.
- Arrow keys move through cards and sidebar controls. Enter opens the selection. Escape closes open options first. Back and Alt+Left restore native view history, scope, search options, pages, scroll position, and title/search focus.
- The app retains at most eight view snapshots in memory. Profile changes clear these snapshots.
- Search opens with focus in the query field. Enter moves focus to the first result.
- Search waits 350 milliseconds after query edits and supports clear, blank, and no-results states.
- Search types start from local settings. At least one supported type stays enabled.
- **Search settings** includes the library selector. For ordinary title searches, server capabilities determine the source, content types, search methods, query limit and Semantic description.
- Inline settings offer PostgreSQL full-text search, title similarity, and exact vector Semantic search with explicit lexical degradation.
- Title only disables Semantic. Its later removal does not restore Semantic automatically.
- Search settings persist in validated version-1 private XDG JSON through atomic file replacement.
- **Refresh** in the expanded sidebar aborts prior loads and searches, invalidates core reads, and reloads server data.

## Accounts and devices

On trusted local servers, pick an account or enter a display name and an invitation. The first administrator needs the server claim code. **Sign out before handing the app to another person.** Closing the window keeps your login.

Screenroom remembers one verified user ID and session token for the selected server. On launch it checks that the server still recognizes the same active account before showing personal information. If the check fails temporarily, choose **Retry** or **Sign out and choose server**. Signing out removes the local login even offline. If the server cannot confirm sign-out, revoke the device from another session.

Screenroom first tries `systemd-creds --user` with a server-specific credential name. It selects the host key (`--with-key=host`) when encrypting. If encryption is unavailable, it tries `/usr/bin/secret-tool` (Arch: `libsecret`; Debian: `libsecret-tools`) with an unlocked Secret Service keyring. The private file `$XDG_STATE_HOME/screenroom/login.json` (default `~/.local/state/screenroom/login.json`) contains the server address, a random identifier and either the encrypted credential or a keyring reference. If neither works, a notice explains that the login lasts only for this session. Screenroom never saves a plaintext token, password or device code. Endpoint overrides, custom settings paths, test namespaces and measurements bypass remembered logins.

For browser sign-in, choose **Get device code**. Scan the QR code or visit the address and enter the code manually. Sign in and confirm the code. Screenroom draws the QR code locally. It contains the server’s HTTPS `/signin` address and the short code in the URL fragment. HTTP works only for loopback addresses. The address and code remain available for manual entry.

Choose **Play on…** on a movie or episode. The menu lists other devices you can control. Open Screenroom on the other device and choose **Refresh devices** if it does not appear.

Settings groups actions by purpose:

- **Account**: Edit your name, create a household or switch between personal and household history. Administrators can invite members and manage roles.
- **Devices**: Choose **Approve device** to enter a code from another screen. Review activity, change permissions or sign out another device. You can also pause, resume, seek or stop playback with an optional message. The server determines which controls you see. The active window reports playback about every five seconds.
- **Playback**: Choose video quality for this session or edit defaults. Device overrides take priority over account and household defaults. Leave a field blank to inherit its value. Choose **Autoplay off** to skip the next-episode countdown.
- **Jellyfin**: Server administrators can link profiles and assign them to other accounts.

The app uses native GTK widgets and server artwork without a web view. A missing poster shows the title over a faint dot pattern.
`src/theme.css` holds the dot theme: a black background, near-black plates, warm white for the person's place, blue for status and progress, and coral for problems.
`src/dots.rs` draws levels, numerals, icons, activity and loading blocks. Activity and loading blocks animate while visible when GTK animations are enabled. The dot pattern stays behind loaded artwork.
Navigation state resets when the process exits. Device-local preferences survive app and backend restarts independently.
The base settings path is `$XDG_CONFIG_HOME/screenroom/settings.json`, or `$HOME/.config/screenroom/settings.json`.
`SCREENROOM_SETTINGS_PATH` overrides the path; `SCREENROOM_E2E_SETTINGS_NAMESPACE` isolates test files.
The `.servers` file beside it stores only addresses and the last selection. Each server has separate search preferences. Additional preference files use a suffix from the server address checksum. Screenroom preserves older files without a server identifier and starts with fresh preferences. If you remove an address, its preferences remain available when you add it again.
**Settings** shows read and write failures above the current section. A failed save preserves your choices for this session.
Choose **Retry saving settings** there. If the retry succeeds, focus returns to **Back**.
Old settings files ignore the obsolete subtitle field; player track choices remain session-local.
The shared core normalizes saved `tmdb` to `all` and preserves unrelated valid settings.

`src/catalog.rs` maps core records into thin UI records. The app does not embed catalog JSON or title artwork.
Catalog artwork comes from core-loaded server bytes. Application icons, TMDB and IMDb link logos, CSS, system glyphs and generic placeholders remain local.
The core owns all RPC and artwork HTTP requests; no API key participates.
A two-thread Tokio runtime executes requests and raster image decode outside GTK's main thread.
GTK's main context publishes metadata before artwork. A serial, bounded artwork task prioritizes cards near the viewport and updates native pictures as bytes arrive.
Append and watch-state updates retain textures for stable artwork URLs.
The pixel cache caps at 256 entries and 96 MiB; the texture cache caps at 512 entries and 96 MiB.
Live pictures retain their textures independently of cache eviction.
Request generations reject stale results; query edits abort superseded requests. View destruction cancels core requests.
Initial load, error, retry, empty results, and missing-image states never substitute embedded catalog data.

No global attribution or technical-credit footer, footer-only request, or artwork inventory appears.
Backend CatalogInfo, artwork credits, provenance, and rights APIs remain available; no provider-credit UI is required.
Per-item title, metadata and artwork rights, creator credits and provenance notes do not appear in the interface.
Ratings, votes, snapshot disclosure, provider references, people roles and character-still labels remain visible.
The server supplies stable artwork references, regardless of name variations.

## Native run

Use an edition-2024 Rust toolchain, `pkg-config`, GTK 4.14+ development libraries, libadwaita development libraries, and GStreamer development libraries.
The Docker build pins Rust 1.98.1 and Debian 13 (Trixie).
On Debian 13, development packages include `libgtk-4-dev`, `libadwaita-1-dev`, `libgstreamer1.0-dev`, and `pkg-config`.
Debian Trixie runtime dependencies:

| Package | Player requirement |
| --- | --- |
| `gstreamer1.0-gtk4` | `gtk4paintablesink` embedded video sink |
| `gstreamer1.0-plugins-base` | Playback, audio conversion, and subtitle parsing |
| `gstreamer1.0-plugins-good` | HTTP, MP4, Matroska, AAC parser, and adaptive demux |
| `gstreamer1.0-plugins-bad` | HLS, MPEG-TS demux, video parsers, and VA-API hardware decoders |
| `gstreamer1.0-libav` | Software video decoders and AAC, AC-3, E-AC-3, DTS and TrueHD audio |
| `gstreamer1.0-tools` | Plugin inspection |
| `gstreamer1.0-pipewire` | PipeWire integration for the compositor harness |

The [Debian Trixie package index](https://deb.debian.org/debian/dists/trixie/main/binary-amd64/Packages.xz) lists these packages.
The runtime image installs these packages explicitly. Its build stage includes `libgstreamer1.0-dev` and `libgstreamer-plugins-base1.0-dev`.
Distribution package names vary. Arch Linux packages the VA-API decoders separately as `gst-plugin-va`.
Hardware decoding also needs the GPU's VA-API driver, such as `intel-media-driver` for Intel or Mesa for AMD.

Check factory availability on Linux without a media endpoint or playback pipeline:

```sh
sh apps/linux/scripts/check-playback-plugins.sh
```

The image also exposes this check as `screenroom-check-playback-plugins`.
The check disables registry-cache updates and exits nonzero if a required factory is absent. It lists hardware decoders without requiring them.
Factory availability does not prove decoder operation, subtitle synchronization, or audio/video output.

From the repository root:

```sh
bash scripts/backend.sh up
bash scripts/backend.sh wait
```

These lifecycle commands require explicit approval and the [backend prerequisites](../../docs/backend.md#persistent-local-instance).
In another terminal:

```sh
SCREENROOM_API_ENDPOINT=http://127.0.0.1:50051 cargo run --manifest-path apps/linux/Cargo.toml --locked
cargo fmt --manifest-path apps/linux/Cargo.toml --all -- --check
cargo check --manifest-path apps/linux/Cargo.toml --locked
cargo test --manifest-path apps/linux/Cargo.toml --locked --bin screenroom-linux
cargo test --manifest-path apps/linux/Cargo.toml --locked --no-default-features --lib
```

The native run needs a desktop session and the persistent backend.
There is no default server. Debug builds also accept HTTP on loopback addresses.
Set `SCREENROOM_API_ENDPOINT` to pin a server for this launch. That setting bypasses the picker and leaves the saved server list and selection intact.
If you set `SCREENROOM_ENDPOINT` or `SCREENROOM_E2E_API_ENDPOINT`, it must match the selected endpoint.
Every server must support account sign-in. Local mode requires an explicit choice from the accounts the server returns. Web setup owns provider credentials and initial connection configuration.
The catalog client allows 15 seconds per request. The separate profile client allows three seconds.
`src/main.rs` owns application setup; `src/home.rs` owns navigation, the sidebar, grids, and details.
`src/backend.rs` loads core metadata pages and decodes artwork.
Home loads rows, libraries and search capabilities in parallel. Once the app knows the season, it requests episodes and series details together. The app waits for all required reads before it displays the page.
Library IDs, titles, order, Home rows and membership come from server responses, not local media-kind filters. Navigation retains stable library and item IDs across reordered records.
Library IDs are opaque; literal `movies` and `tv` values imply no special behavior.
Library, child and search grids show the first 100 results, then offer Load more when more results are available.
Append preserves API order and stable IDs. A continuation failure retains visible entries and its token for Retry.
Context changes cancel obsolete requests. Repeated tokens, page limits and operation deadlines bound further reads.
Metadata choices and credits still consume their continuations before display.
`src/catalog.rs` maps records; `src/state.rs` owns stable-ID navigation and search request state.
`src/search.rs`, `src/poster.rs`, and `src/theme.css` isolate search controls, poster art, and the app theme.

## Native playback

`src/playback.rs` owns the embedded GTK paintable, GStreamer pipeline, native controls, and serialized shared-client actor.
The default `native-ui` feature requires the real GTK/GStreamer libraries.
The headless library target tests presentation, navigation, pagination, timeline offsets, final positions, and report order without those libraries.

The player places ten-second skips around Play/Pause below the dotted timeline. Hover or focus the timeline to see a timestamp. Wider windows show volume beside mute and a shortcut to subtitles. Playback settings always offer volume, audio and subtitle choices, including Off. Fullscreen sits at the right end of the transport row.
One press of **Play** or **Resume** starts fullscreen playback in the main window.
Dots indicate a wait for video. Screen readers receive the status “Loading video”.
Pause becomes available once playback starts and stays available during a reconnect.
Skips, track changes and timeline input require a picture from the current stream.
Back, Escape and Backspace remain available during startup and recovery.
Controls fade after three idle seconds of playback, even after keyboard or remote navigation.
Each key restarts the timer. Focus returns to the video before controls disappear.
Pause, open menus, timeline drags, and errors keep controls visible.
During playback GTK asks the desktop to prevent idle sleep. Pause and teardown release that request.
When controls disappear, the first arrow or Select press reveals them without a playback action.
The player restores the details page and previous fullscreen state on exit.
The gateway negotiates track changes, except embedded audio during direct play, which the player switches itself.
WebVTT uses gateway subtitle URLs, and GTK draws the captions; burn-in remains a gateway transport choice.
`src/media.rs` owns the pipeline and the capability probe. It opens each decoder once and advertises only those that work, hardware first: H.264, HEVC, AV1 and VP9 with their largest size and bit depth.
Software decoders count up to 1920×1080. HDR counts from GTK 4.16 with GTK sink 0.14; otherwise the server converts HDR titles.
Decoded frames stay in GPU buffers up to the screen. The diagnostics line and the measuring command show the memory type.

**Video size** starts at Fit, which keeps the full frame. Fill crops the center to cover the screen. Zoom 1.1× through 1.5× enlarges the fitted frame to trim bars encoded in the picture. Choose Fit to reset without restarting playback. Controls and app captions stay inside the window.

**Quality** in Settings and the player offers Auto, Original, 4K, 1080p and 720p, as the [playback contract](../../docs/playback.md#native-capabilities-and-quality) defines them. The choice lasts for this session.
A server without this feature shows a short note instead.
Each stream gets a fresh `playbin3`, bus and video sink. The player waits for preroll before it selects streams.
Direct HTTP reads time out after eight seconds. The player checks for a picture within 20 seconds of local startup.
It also checks for a fresh picture within eight seconds of a local seek or ten seconds during continuous playback.
Pause and timeline previews suspend the continuous playback check. Heartbeats keep the last confirmed position until a new picture arrives.
After a read interruption, early end or converted video timeout, the player can reconnect once at the last confirmed position.
If the original fails or times out, the player requests one conversion at that position. Both paths preserve the pause state.
Screen readers announce this attempt.
The player buffers up to 20 seconds or 128 MiB. It pauses when little is left and resumes by itself.

Press `i` or Info for the diagnostics line: mode, codec, resolution, decoder and dropped frames. It is off by default.
An absent sink or required decoder produces an explicit error. Runtime plugin or transport failures stop local media.
One conversion fallback is available per session, automatic or from the settings menu.

### Measure playback

```sh
screenroom-linux --measure "Title" --quality original --seconds 30
screenroom-linux --measure /path/to/file.mkv --seconds 30
```

The first argument is an exact title, an item ID, or a local file. A title or item ID opens the same sign-in screen as the app. It opens a real playback session and closes it at the end; it can change watch progress. Local file measurements need no server.
`--quality` takes `auto`, `original`, `4k`, `1080p` or `720p`. `--at SECONDS` sets the start, and `--sound` turns sound on.
The command prints mode, codec, resolution, decoder, memory type, average frame rate, dropped frames and waiting time, then the same numbers as one JSON line. It prints no URLs or tokens.
Hardware decoding without copies shows a decoder marked `hardware` and memory `DMABuf`.

Close, Escape, background, profile change, app disposal, or player replacement stops local media immediately.
No picture-in-picture or background playback exists.
The control actor submits the fixed final logical position after any prior control operation. If you exit during startup, it uses the gateway’s start position when available. Without a known position it leaves cleanup to lease expiry.
An application hold permits bounded control cleanup after the last window closes.
An ambiguous final report triggers a state read, not a repeated personal write.
Lease expiry handles abandoned sessions and remote cleanup that fails.

Control capabilities, gateway media URLs, exact create/update requests, and track choices stay in memory.
They never enter settings, view snapshots, or logs. Native GStreamer diagnostics remain disabled to protect bearer URLs.
Native failure traces distinguish player setup, session creation, failures before the first frame, and failures after it.
They include only fixed stage and reason codes, not GStreamer error text, media URLs, or session identifiers.
Create and transport retries reuse exact request bodies and UUIDs.
Report failures stop media and block further reports; a state read never authorizes ambiguous event replay.
Heartbeats run every 15 seconds. Progress reports run every 10 seconds while playback advances.
Transport offsets apply once; backward seeks preserve event sequence order.
The seek slider spans zero through the logical duration.
A target before the current transport offset requests a new gateway timeline at that exact logical position.
The player preserves that target for exact retries. A local seek requires a stable pipeline and a picture from the matching GStreamer segment.
Until the seek succeeds, recovery and final stop reports use the last confirmed position.

Native playback requires a gateway media endpoint and a Jellyfin profile link for the active personal or household history. When the server reports a changed profile revision, the app stops playback and discards personal views, artwork and navigation history.
Source support does not prove Linux runtime, codec, subtitle synchronization, or live-provider acceptance.
The compositor harness declares the same GStreamer development and runtime packages.

## Headless Wayland E2E tests

Use Docker with a Linux daemon; Docker Desktop works without host display access.
The first build downloads Debian packages, Rust dependencies, and base images.

```sh
bash apps/linux/tests/e2e/run.sh
E2E_CATEGORY=happy-path bash apps/linux/tests/e2e/run.sh apps/linux/build/e2e-happy
E2E_CATEGORY=retry bash apps/linux/tests/e2e/run.sh apps/linux/build/e2e-retry
E2E_CATEGORY=regression bash apps/linux/tests/e2e/run.sh apps/linux/build/e2e-regression
```

The script builds `screenroom-linux-e2e:local` and runs native Cargo checks, unit tests, and the app build.
Its build context uses the repository root for path dependencies; runtime clients contain no fixture API server.
The Dockerfile-specific allowlist excludes unrelated applications, local builds, and repository metadata.
The runtime image contains the app, test binary, byte-only origin forwarder, helper scripts, and system runtime packages.
The runner requires the shared backend descriptor and verifies readiness and instance identity before app startup.
It joins the descriptor's Compose client network and forwards loopback bytes to the same Envoy edge.
It never starts or stops an API server or substitutes fixture responses.
It compiles the integration test with `cargo test --locked --features e2e --test e2e --no-run`.
BuildKit retains Cargo registry, Git, and target caches between builds.
Source-only edits reuse compiled dependencies; test-only edits do not rebuild the app.
The runtime executes Cargo's compiled integration test binary with standard Rust test discovery and output, without Cargo or a Rust toolchain.
The `e2e` feature gates this test target; ordinary checks do not start a display.
WayDriver and its Mutter backend crates are development dependencies pinned to 0.3.10.
The image uses a non-root Mutter compositor, a headless output, Mesa software rendering, and GTK's Cairo renderer.
The app requires the Wayland backend; Mutter disables X11.
No X11 server, Xvfb, GPU device, privileged mode, host mount, or host display socket participates.
The container uses the shared client network, not `--network none`; private backend ports remain outside that network.
It drops all capabilities and limits memory and process count.

`E2E_CATEGORY` selects `happy-path`, `retry`, `regression`, or `all` (the standalone default).
Unknown categories and conflicting legacy selectors fail before output cleanup or Docker access.
Every scenario uses WayDriver `Session` and XPath locators over AT-SPI on a private D-Bus session.
`happy-path` runs one short native journey through the five canonical capture states, requiring real catalog, search, and artwork readiness.
`retry` runs unavailable-server recovery and artwork-stream fault checks against the configured backend.
`regression` runs two independent scenarios: catalog/preferences and search/history.
Set `SCREENROOM_USER_ID` to a dedicated local test account UUID. The harness checks that the account has a unique display name before selecting it on the sign-in screen.

Real-data journeys discover a library and movie with published artwork through the public core and fail explicitly when that prerequisite is absent. They assert server-defined Home membership and watched/progress labels, native artwork decoding, settings persistence/save failure recovery, pending search and real Refresh. Unit tests retain profile-generation, episode artwork, pagination/cache and explicit watched-state boundaries. No fixed title, source/library ID or result count is required. Each locator has a ten-second deadline; the runner bounds the test process.
WayDriver manages Mutter, PipeWire, WirePlumber, application startup, and subprocess cleanup.
Its Mutter backend captures the compositor output through PipeWire.
Only `happy-path` captures the five asserted UI states during one journey and lets GTK paint before each capture. Regression scroll assertions compare transient frames but do not publish PNGs. Navigation uses native accessibility actions, alongside pointer scrolling, keyboard input and direct widget clicks; it does not inject application state.
It decodes every PNG and requires 1280×800 pixels with more than eight RGB colors.
It captures the initial Home before any status appears.
It holds all five captures in memory and writes them only after every assertion and session shutdown succeeds.
A 75-second container command timeout bounds each scenario, with a five-second forced-stop grace period. `all` runs four separate container invocations, not one combined timeout.
The script removes the container on exit.

Artifacts default to ignored `apps/linux/build/e2e/`:

| Artifact | Purpose |
| --- | --- |
| `home.png` | Initial All Home with poster rows, collapsed sidebar and no status. |
| `sidebar.png` | Home with the expanded sidebar and Refresh, without subtitle controls or attribution footers. |
| `library.png` | Discovered real library with the sidebar collapsed. |
| `search.png` | Title search for the discovered movie within its library. |
| `detail.png` | Discovered movie details; no player session. |
| `<scenario>-accessibility.xml` | Application accessibility tree saved when a scenario reaches cleanup. |
| `e2e.log`, `build.log` | Rust test, Mutter, D-Bus, and image-build diagnostics. |
| `app.log` | Completed core reads, artwork byte counts, search results, and preference readbacks. |
| `backend-instance.json`, `settings-path.txt` | Shared backend identity and isolated local settings path. |

To retain a separate run, pass another output directory under `build/`:

```sh
bash apps/linux/tests/e2e/run.sh apps/linux/build/e2e-repeat
```

Each run clears all five known PNG outputs before the build; failures never retain success screenshots in that output directory.
Retry and regression publish no canonical PNGs. Multi-scenario runs attempt every selected scenario, keep diagnostics in scenario-named subdirectories, and concatenate test output into `e2e.log`; `all` also copies the successful happy-path PNGs to the output root, removing them if any selected scenario fails.
Use a fresh directory to separate other diagnostic artifacts from prior runs.
The script prints errors and returns a nonzero exit status on failure.
It copies available container diagnostics before cleanup.

For harness failure checks, the script forwards `E2E_REQUIRED_LABEL`, `E2E_RESOLUTION`, and `E2E_APP` environment variables.
An absent extra label, invalid resolution, or absent application executable causes failure without success screenshots.
These variables affect only the external test harness, not application behavior.

Run the separate fault/recovery test with:

```sh
E2E_CATEGORY=retry bash apps/linux/tests/e2e/run.sh apps/linux/build/e2e-fault-recovery
```

This test gates the per-client forwarder until GTK shows a sanitized read error and Retry.
It then permits traffic to the same shared backend and invokes GTK's Retry action.
A per-client transport gate adds `Connection: close` to artwork GET requests, drops one stream and delays later responses. It preserves server response bytes and leaves RPC streams untouched. Metadata must remain usable during artwork delay; the deadline must stop further image requests. Refresh must recover actual server artwork. This journey requires enough published artwork to exercise multiple requests.
The test never kills or restarts the shared backend or injects successful catalog fixtures.
`fault-accessibility.xml` and `artwork-deadline-accessibility.xml` record the GTK trees after the two successful phases.
The scenario creates no PNGs. The Docker entry point bounds the container run.
Legacy `E2E_TEST=fault_recovery` remains an alias for `retry`; `E2E_TEST=home` maps to `all` to retain its former exhaustive coverage. Prefer `E2E_CATEGORY` for new commands. Do not combine conflicting selectors.

## Limits

These E2E tests cover one 1280×800 software-rendered Linux environment.
They do not exhaust keyboard paths, narrow-window layouts, assistive technologies, GPU drivers, or other clients.
Home expectations come from the test account’s current profile-linked progress. Both the app and the test client sign in before reading personal data.
The backend executes Semantic through exact vectors and reports lexical degradation explicitly. Every nonblank search uses a core RPC.
The screenshots support human inspection; the test does not compare pixels against a baseline.
The default app wrapper captures application output in `app.log`. WayDriver suppresses PipeWire/WirePlumber output.
Debian package repositories and base-image tags receive updates; the harness does not promise bit-identical images or screenshots.

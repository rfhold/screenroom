# Screenroom Web

Use **Home**, **Search**, **Libraries**, and **Settings** from the sidebar or bottom bar. On narrow screens expand the sidebar for **Movies**, **Shows**, and **Collections**. These views filter catalog pages by title type. Load more to continue through mixed pages. The catalog exposes collection titles without their membership. Expand the sidebar for library shortcuts and **Refresh**.
Home shows a horizontal **Continue watching** row when available, then rows of recently released movies, recently added movies, recently released TV, and recently added TV, and a catalog grid. Empty rows stay hidden. A failed row offers a retry.
Use the arrow keys or a remote to move, Enter or Select to open a title, and Escape or Back to return. On desktop, move left from the first card to reach the sidebar and right to return. Scrolling never moves the selection. Search opens with focus in the query field. Down moves to the active search mode. Enter moves to the first result.
The Rust WASM client core reads metadata, artwork, credits, ratings, and search through the persistent backend's public gRPC-Web API.
Managed Jellyfin connections supply real provider data through backend adapters; the app contains no catalog snapshots or image bundles.
A plain cover with the title, or a dot icon beside a title, stands in for missing or unavailable artwork. Cards near the viewport request artwork first.
Cards open details or browse children; Movie and Episode details expose gateway-backed **Play**.
On a season page, the first card in the episode row returns to the season overview. The watched button asks for confirmation before changing a group of episodes.
Watched snapshots remain separate from Continue Watching progress, Up Next, and addition order; none implies watched completion.
The static public website lives separately in [`../../website/`](../../website/).
The [wire contract](../../docs/client-api.md) places catalog RPCs in `screenroom.catalog.v1` and UserService and AccountService in `screenroom.user.v1`.
The client starts with an endpoint and timeout. After sign-in it creates a fresh session client using the returned account ID and token.

## Accounts and households

Screenroom checks the server's sign-in mode before loading personal content. Open `/signin` to set up the first administrator with the server's claim code. Trusted local servers offer a user picker. Passkey registration requires a claim or invitation code. OIDC redirects to the configured provider and returns to `/signin`. Session storage carries the temporary verifier and any pending device code and expiry across that redirect. Browser session tokens stay in memory, so a reload requires sign-in again.

To sign in another screen, scan its QR code or choose **Enter a device code** on the web sign-in page. Already signed in? Open **Settings → Devices → Enter a device code**. Check that the codes match and confirm the account. The code expires after five minutes. Choose **Get a device code for this browser** only when the browser itself needs approval from another screen.

In **Settings**, approve a device only when you recognize the code it displays. **Sign out** ends this session. Household managers can invite members and edit household defaults. Server administrators can manage accounts, change household assignments, and link personal Jellyfin profiles. To link the household profile, enable household history before opening **Jellyfin profile**. Switching history clears the current catalog and playback state.

Under **Playback defaults**, open **This device**, **Your profile** or **Household** to edit a scope. Device playback defaults override user preferences, which override household defaults. Use **Devices and activity** to inspect recent playback, share a device, allow control of a personal device, or control available sessions. Managers can stop household playback with a message. Choose **Play on…** on a title and select an available device to send it there. The browser checks for commands every five seconds while visible.

## Playback

The [playback guide](../../docs/playback.md) owns session, identity, media, uncertainty, and security rules.
The player uses ordinary shared WASM `Client` methods, not the operator capability.
Video, HLS, and subtitles use validated gateway media URLs outside gRPC/WASM; the browser never contacts Jellyfin.
Playback requires an active account, a current personal or shared Jellyfin link, and backend-owned Quick Connect authorization. A changed profile on the next account refresh clears personal views and ends active playback.
The gateway never substitutes the indexing profile for an absent personal link or enables Quick Connect automatically.
The [Jellyfin guide](../../docs/jellyfin.md#personal-playback-authorization) owns that prerequisite.

**Play** and **Resume** request the live personal resume position. When partial progress is available, **Start over** requests the beginning.
Each action grants a one-use in-memory launch intent and opens `/play/[itemId]` with source/library scope and a validated internal return path.
**Back to details** and Escape return to that detail URL; browser Back restores the prior view.
Direct entry, reload, and browser Forward show an explicit **Play** button without creating a session.
The black stage preserves the video aspect ratio, with compact title and playback-control overlays.
Dots appear until video starts and whenever it buffers. Screen readers announce each state. Playback errors show a message and recovery actions.
An optional **Fullscreen** action uses the browser API and reports unsupported or failed requests.
Labelled controls provide play, pause, seek, mute, and volume. During active playback they fade after about three idle seconds. The first directional or Select input reveals them.
On narrow screens the ten-second jumps and Play or Pause sit at the center. The seek bar shows the target time on hover, drag or keyboard focus.
**Subtitle tracks** offers direct selection when the session includes subtitles. **Playback settings** retains the native audio and subtitle selectors and session information.
Use **Video size** to switch between **Fit** (the entire frame), **Fill** (a centered crop) and **Zoom** (1.1× to 1.5× from Fit for bars encoded in the picture). Changes keep the current video playing. Burned-in captions crop with the picture.
Reduced motion disables the dot animation on placeholders and the player fade.
**Playback settings** contains track choices and expandable session information with explicit check/retry actions.
Audio and subtitle choices renegotiate transport. Subtitle options mark tracks shown in the video and unavailable tracks, and include **Off**.
The initial conservative profile targets H.264/AAC MP4 and HLS through native video or pinned `hls.js`.
Preparation uses a 30-second deadline; control uses 10 seconds. The catalog client allows 15 seconds per request.
Autoplay refusal exposes an explicit Play action.

Ordinary rerenders, viewport changes, and fullscreen changes preserve the player and its session.
Close, navigation away, profile mutation, and unmount stop media and submit the final known position.
Read-only **Check playback status**, under **Session information**, preserves position and pause state for an unchanged transport.
Ambiguous outcomes trigger state checks, not automatic personal-report replay.
Explicit create/transport retries retain the same UUID and exact body only in memory.
Reload restores no playback authority or journal.
Control capabilities and media URLs never enter localStorage or navigation state.
The video sets anonymous cross-origin mode before URLs; the document and media paths use no-referrer.
Native player UIs remain excluded; Safari and real-provider compatibility need separate acceptance evidence.

## Run

Native SvelteKit routes are `/`, `/libraries`, `/libraries/[libraryId]`, `/titles/[itemId]`, `/search`, `/play/[itemId]`, and `/maintenance`.
IDs are opaque and URL-encoded. Source/library queries preserve read scope; search queries preserve terms and filters.
Old root-query links canonicalize without mutations. Missing titles, libraries, and invalid ancestry show Not found.
Browser Back/Forward restore bounded in-memory catalog/search pages and view position after metadata is ready; profile changes clear those snapshots.
The shared layout loads global styles on every route. Static hosts must serve the generated `index.html` fallback for deep routes.

Use Node `^22.17.0 || >=24.0.0` and pnpm `12.18.0` from the root package manifest.
For local development with the default Compose backend port, run these commands from the repository root:

```sh
pnpm install --frozen-lockfile
# In a separate terminal, from the repository root:
bash scripts/backend.sh up
# Then:
VITE_SCREENROOM_API_ENDPOINT=http://127.0.0.1:50051 pnpm --filter @screenroom/web dev
```

Backend startup requires explicit approval and the [backend prerequisites](../../docs/backend.md#persistent-local-instance).
Standalone Web defaults to `https://preview-screenroom.holdenitdown.net`. `VITE_SCREENROOM_API_ENDPOINT` selects another approved instance origin.
Public artwork URLs must share the API origin.
If the standalone app uses a different origin from the API, the backend must allow the app's exact origin through CORS.
The preview deployment sets no cross-origin browser allowlist.
Every mode requires a session. Local users choose an account on the sign-in screen. A failed status check offers Retry. Jellyfin setup requires a signed-in server administrator.
Vite accepts `SCREENROOM_API_ENDPOINT` when `VITE_SCREENROOM_API_ENDPOINT` is absent.
Ordinary Vite builds compile these public settings; preview environment changes do not update them.
The [Pantheon Web image](../../docs/deployment.md) sets `VITE_SCREENROOM_SAME_ORIGIN=1` and uses the browser origin instead of the standalone endpoint.
The shared Gateway routes operator RPCs directly to the operator service.
Validated localStorage settings use an origin/endpoint/user/namespace key; failed writes retain in-memory choices and show a warning.

`predev`, `prebuild` and `precheck` run [`scripts/prepare-core.mjs`](scripts/prepare-core.mjs), which checks freshness and rebuilds stale artifacts through the root WASM build script. Cargo checks source changes incrementally, not just output-file existence. Install Rust's `wasm32-unknown-unknown` target and the matching `wasm-bindgen` CLI from the [client API guide](../../docs/client-api.md#build-the-core). Generated JS/types/WASM stay under `target/client-core/wasm`. Vite bundles the imported WASM asset into production output. Generated binaries stay outside Git.

## Libraries

**Libraries** shows members the library sync status. Administrators can see each connected server, its libraries with saved and missing posters, and its sync: state, next run and last result.
**Sync now** starts a sync. Progress updates every 3 seconds while one runs and every 30 seconds otherwise; a hidden page does not poll.
Recent syncs form a row that differs by shape as well as colour. Choose one to open its log, then filter by problems or errors.
Direct `/maintenance` entry does not depend on public catalog initialization.
Local Compose and Pantheon route `OperatorService` to the index operator. Server tools use the same signed-in client as catalog reads. Keep trusted local installations on a private network.

Choose **Add server**, enter a backend-reachable Jellyfin URL and administrator API key, then choose **Connect**.
Select an enabled profile and 1–32 distinct supported libraries, with at most one collections library.
**Save** creates the connection and starts its first sync.
The [Jellyfin guide](../../docs/jellyfin.md#web-setup) owns the full procedure, destination security, private files, and first-add limits.
URL/key changes invalidate discovery and selections; success, Cancel setup, and unmount clear the browser's key.
The browser retains the key only in memory. Backend private key files provide no encryption at rest.

An ambiguous save offers explicit **Retry save** with the same in-memory UUID and exact body; no automatic mutation retry exists.
Reload reads server state without another mutation.
Page entry and reload never read or replay older valid or corrupt browser journals.
There are no recovery tabs, UUID exports, old-origin migrations, or automatic configure-to-start continuations.
The standalone dashboard and older maintenance APIs are not supported interfaces.
The [operator API boundary](../../docs/client-api.md#operator-capability) owns typed errors, cancellation, exact integers, and request ambiguity.
These instructions authorize no backend restart, provider work, worker activation, or runtime change.

## E2E tests

```sh
pnpm --filter @screenroom/web test:e2e:install
pnpm --filter @screenroom/web test:e2e
```

Install Chromium once; later E2E runs reuse its binaries.
Playwright owns only its Vite development server on `127.0.0.1:4176` and attaches to the shared persistent backend.
`SCREENROOM_E2E_WEB_PORT` overrides that port; the backend must allow the resulting browser origin through CORS.
It verifies descriptor identity and real readiness; it never starts or stops an API server.
`SCREENROOM_E2E_API_ENDPOINT` and `SCREENROOM_API_ENDPOINT` must match the descriptor origin when both are set.
Each browser context uses an isolated local settings namespace, not a mock profile or backend identity.
The port must be free; Playwright does not reuse another server.
Vite uses its normal dependency cache; the suite does not perform a production build.
Attached tests use actual source IDs and capability-driven reads, not fixed titles, rows, library IDs, or provider logos.
The [suite source](e2e/home.spec.ts) defines current assertions; a browser build does not prove coverage of every public interaction.
Network assertions restrict public reads to app assets and the configured backend's public RPC/artwork paths.
Direct provider images and S3 remain forbidden; this attached browse suite does not establish playback acceptance.
Chromium uses desktop `1440×900` and mobile `390×844` profiles, deterministic locale, dark color scheme, and reduced motion.
Playwright uses one worker and serial tests across both profiles.
These profiles establish neither native mobile browser support nor a complete accessibility audit.
Showcase export requires current suite output; historical static images prove no current provider integration or playback.
Playwright attachments and failure traces stay in `apps/web/e2e/build/results/`. Automatic screenshots stay off, including on failure. Failure traces can contain browser snapshots and embedded screenshots; the suite retains no successful traces.
The wrapper first discovers tests with the actual CLI project, grep, path, and category filters.
Unknown categories and empty selections fail before cleanup, preparation, server startup, or artifact writes.
After nonempty discovery, the wrapper removes canonical showcase inputs so startup failures cannot leave stale export inputs.
A happy-path tag alone creates no captures; export requires explicit capture code and complete current output.
The real-catalog showcase journey explicitly captures Home, sidebar, library, search, and detail for both profiles after verifying loaded artwork and scoped reads.
Playwright clears previous results.
The repository ignores these artifacts; production builds preserve them because they live outside `apps/web/build/`.
Remove `apps/web/e2e/build/` to clear all E2E artifacts.

Validate types and production output separately:

```sh
pnpm --filter @screenroom/web check
pnpm --filter @screenroom/web build
```

The E2E suite covers the development server, not the production output.
For attached browser tests and the production smoke test, set `SCREENROOM_API_ENDPOINT` to the approved descriptor endpoint. Set `SCREENROOM_E2E_USER_NAME` to a unique local account display name. The browser test clicks that account on the sign-in page.
Keep those variables set for both commands:

```sh
pnpm --filter @screenroom/web build
node apps/web/scripts/test-production.mjs
```

Both endpoint aliases must match the descriptor, and any explicit `VITE_` values must match the artifact's intended installation.
The helper requires workspace dependencies, Chromium, a current WASM artifact, and the backend helper's Python 3/grpcurl/Buf prerequisites.
It checks prepared-core freshness, owns preview port `4176`, refuses an occupied port, and attaches without backend lifecycle changes.
The production artifact must match the attached endpoint. Rebuild it when the endpoint changes.
It checks WASM, source-driven Home, honest empty state, and core-loaded artwork.
No logo, row count, fixture equality, or title is mandatory.
The helper writes a sanitized request record without screenshots, then stops only its preview process.
These checks do not establish live provider, TLS, credential-volume, device, or onboarding acceptance.

### Isolated browser contracts

The [indexing configuration](e2e/indexing.config.ts) selects server setup, telemetry, and public-WASM fault tests against controlled local responses.
The [maintenance configuration](e2e/maintenance.config.ts) selects the sync page tests, including one against a production build.
These suites use real shared WASM exports but isolated HTTP/wire test support, not a product mock adapter or attached Jellyfin dataset.
Their source defines coverage; passing isolated checks does not establish attached real-source acceptance.
The [testing guide](../../docs/testing.md) separates these layers from live installation, provider, and platform acceptance.

For isolated playback checks, use:

```sh
pnpm --filter @screenroom/web test:playback
node --test apps/web/tests/watched.test.mjs
```

`test:playback` prepares fresh owned WASM and runs controller plus mounted browser tests.
It requires Chromium and `ffmpeg` with `libx264`/AAC, alongside workspace dependencies and the WASM toolchain.
The browser cases decode generated owned MP4/HLS and load anonymous WebVTT across distinct isolated SPA/API origins.
They mount actual details and test desktop/narrow player geometry, modal isolation, exit focus/scroll, and session retention across viewport changes.
Their HTTP double supplies no product catalog and proves no live gateway-plus-provider behavior.
The [canonical checks](../../docs/testing.md#playback-checks) own the complete prerequisites, database boundary, and separately authorized real-provider cases.

### E2E categories

Set `E2E_CATEGORY` to select a category. Standalone runs default to `all`.

| Category | Covers |
| --- | --- |
| `happy-path` | Source-driven Home and browse flows. |
| `retry` | Unavailable RPC and recovery through Retry. |
| `regression` | Current public contract assertions from the suite source. |
| `all` | Every category. |

```sh
E2E_CATEGORY=happy-path pnpm --filter @screenroom/web test:e2e
E2E_CATEGORY=retry pnpm --filter @screenroom/web test:e2e
E2E_CATEGORY=regression pnpm --filter @screenroom/web test:e2e
E2E_CATEGORY=all pnpm --filter @screenroom/web test:e2e
```

Unknown and empty category values fail before server startup or WASM preparation.
A filter with no tests fails and preserves current artifacts. Each nonempty selection clears canonical showcase inputs first.
Capture code requires the `@happy-path` tag; retry and regression selections supply no canonical export inputs.
Root export orchestration selects `happy-path`; non-export orchestration defaults to `all`.

Each test declares its category through a Playwright tag. To add a category, extend `e2e/categories.mjs`, tag its tests and update this table. Keep canonical capture authority exclusive to `happy-path`.

`node --test apps/web/scripts/test-e2e-preflight.mjs` checks no-match artifact preservation with synthetic sentinel files and restores prior files afterward.

## Structure

- [`src/lib/theme.css`](src/lib/theme.css) owns the dot theme: colours, the focus field, levels, sliders and buttons.
- [`DotText.svelte`](src/lib/components/DotText.svelte), [`DotIcon.svelte`](src/lib/components/DotIcon.svelte), [`Activity.svelte`](src/lib/components/Activity.svelte) and [`Waiting.svelte`](src/lib/components/Waiting.svelte) draw dot numerals, large icons, running dots and loading blocks. Dots never cover posters or video.
- [`src/lib/core/remote.ts`](src/lib/core/remote.ts) moves focus for arrow keys and remotes.
- [`src/lib/components/Home.svelte`](src/lib/components/Home.svelte) owns the persistent shell and Home rows; neighboring components own the sidebar, breadcrumbs, search, details, and cards.
- [`src/lib/core/navigation.ts`](src/lib/core/navigation.ts) validates URL state against server libraries and item records and builds real navigation links; the shell reads SvelteKit's reactive `page.url`.
- [`src/lib/core/client.ts`](src/lib/core/client.ts) initializes WASM, maps server records, validates local settings, and owns reference-counted artwork object URLs.
- [`src/lib/core/search.ts`](src/lib/core/search.ts) maps search controls to core RPC requests; it contains no search algorithm.
- [`src/lib/components/RemoteImage.svelte`](src/lib/components/RemoteImage.svelte) loads artwork bytes through the core and releases object URLs on cleanup. The image cache retains only mounted consumers.
- No catalog snapshots or artwork are bundled in the Web app. All images use core-loaded bytes and reference-counted blob URLs.
- [`src/lib/components/Maintenance.svelte`](src/lib/components/Maintenance.svelte) owns polling and the page; `SyncJob`, `SyncLog` and `RunMark` beside it show one server's sync, its log and its past runs.
- [`src/lib/core/sync.ts`](src/lib/core/sync.ts) is the only caller of the sync RPCs; [`src/lib/core/sync-view.ts`](src/lib/core/sync-view.ts) holds wording, polling delay and log filtering.
- [`src/lib/components/AddServer.svelte`](src/lib/components/AddServer.svelte) owns private-key entry and managed setup through the shared operator client.
- [`src/lib/core/operator-state.ts`](src/lib/core/operator-state.ts) retains exact in-memory request bodies for explicit same-session Retry.
- [`src/lib/components/Player.svelte`](src/lib/components/Player.svelte) owns video/HLS, track controls, and anonymous gateway media.
- [`src/lib/components/PlaybackScreen.svelte`](src/lib/components/PlaybackScreen.svelte) owns the viewport modal, focus, scroll lock, and fullscreen action.
- [`src/lib/core/playback.ts`](src/lib/core/playback.ts) owns in-memory playback requests, ordered reports, reconciliation, and final-position capture.
- [`src/lib/core/playback-lifecycle.ts`](src/lib/core/playback-lifecycle.ts) revokes the active player before profile mutations.
- [`e2e/home.spec.ts`](e2e/home.spec.ts) owns the attached public interaction assertions.
- [`vite.config.ts`](vite.config.ts) preserves the `index.html` SPA fallback.
- [`src/routes/+layout.ts`](src/routes/+layout.ts) disables server-side rendering.

## Backend and local settings behavior

The shared poster shows a filled dot for watched and a hollow dot for unwatched. Unknown status has no dot.
Accessible labels distinguish both known states.
Progress bars remain independent, even at 100 percent. Series and seasons gain no inferred completion.
Detail actions can update the linked profile. Season and show changes require confirmation of the episode count.
Playback reports write personal provider state through the gateway and invalidate local reads after confirmed effects.
Watched state comes through the core from persisted backend snapshots, not browser provider requests.
Rendered screens receive no push updates; refresh or another read obtains current state.
See the [watched contract](../../docs/client-api.md#watched-state) for unknown values, source selection, and freshness.
Backend acquisition requires separate [configuration and activation approval](../../docs/backend.md#watched-snapshots).

Title details place the poster beside the title. On narrow screens the actions and synopsis span the full width below them. Ratings, scale, votes and valid IMDb and TMDB links appear beside the title metadata. Each provider icon opens its title page in a new tab.

**Crew** and **Cast** scroll sideways in separate rows. Portraits use initials when artwork fails or the server has no image. Character stills retain their labels.

Select a person to see their titles in the current source and library. Type part of a title to narrow that list. Remove the person filter to return to ordinary Search. Back restores the prior view.

**All** searches titles and people. **Titles** uses the ordinary search filters. **People** searches names. The public client calls `search_people` and `list_person_titles` with the source and library scope. Each result list has its own page token and retry state.

Home covers all libraries. Browse and Search use the selected library. Back restores the prior screen; breadcrumb links open specific ancestors. Search waits 350 ms after query edits and cancels stale timers. Movies and Shows default on; Episodes defaults off. At least one type and one search method remain selected.

The Catalog selector intersects catalog membership with the query, library, types and methods. Library IDs, labels and ordering come from ListLibraries. Available methods, types, sources and the maximum query length come from GetSearchCapabilities. Search settings displays only supported options. Empty results do not imply a provider connection problem. Fresh Search resets catalog scope and methods; reload, history and detail-return links preserve the current scope.

Search types persist in validated version-1 localStorage settings, not a server profile or account. URL types take precedence.
Search methods reset on each fresh search. Search waits 350ms after query edits, cancels prior requests, and rejects stale generations.
Semantic matches by meaning. If the server reports a fallback, Search explains that matching by meaning was unavailable for some or all results. Title only disables Semantic without automatic restoration.

The server stores subtitle language defaults. The player can change tracks during a session.
The shared core normalizes saved `tmdb` to `all` and preserves unrelated valid settings.
Library IDs are opaque; literal `movies` and `tv` values imply no special behavior.
Refresh invalidates core reads and rereads the current screen and search capabilities.
Success appears only after reads complete. The client requests neither footer-only CatalogInfo nor the global ListArtwork inventory.
Item provenance, metadata dates, title rights, and metadata rights remain server-owned.
Initial RPC and search failures expose errors and Retry, never hidden local fixture fallbacks.

## URL navigation

The [SPA routes](#run) encode the destination in the path and retain context in query parameters:

- `/` — Home.
- `/signin` — account setup, sign-in and OIDC return.
- `/settings` — profile, household, playback defaults, device access and search defaults.
- `/libraries?kind=Movie`, `Series` or `Collection` — catalog by type.
- `/maintenance` — connected servers and their syncs.
- `/libraries/<public-library-id>` — browse a server-supplied library.
- `/titles/<public-item-id>` — open a title or browse its children.
- `/search?library=<public-library-id>&q=<query>` — library-scoped search.
- `mode=Titles` or `mode=People` — limit search results. The default is **All**.
- `person=<credit-id>&name=<display-name>` — filter by person ID. The name labels the filter. The optional `q` parameter narrows the title list.
- `source=<supported-provider>` — catalog filter. A fresh search uses `all`; a direct link without a filter can use the saved setting.
- `types=Movie,Series,Episode` — enabled search types; `methods=text,fuzzy,semantic` — enabled methods, with optional `titleOnly`.

Links support normal browser navigation and new tabs. The core resolves title IDs and ancestry through GetItem. Query edits replace the current history entry; links and filter changes create history entries. URL filters take precedence over saved type preferences. **Search settings** contains the library, catalog, media types and methods. Escape closes it and returns focus to the button. Selected filters remain active.

## Provider data

Public and operator control use shared WASM clients; media uses the gateway HTTP routes.
Page loads never call Jellyfin, S3, or external image services directly.
Managed setup sends the key to the operator RPC, not directly to the provider.
External links require a user click. App startup and builds perform no provider import.
Runtime product mocks, TMDB importers, fixture feeds, and demo-user bootstrap are not supported interfaces.
Provider acquisition requires separate operational approval; the [Jellyfin guide](../../docs/jellyfin.md) owns supported setup and key ownership.

## Rights and attribution

The app has no global attribution or technical-credit footer, footer-only requests, state, styles, or retries.
Backend CatalogInfo, artwork credits, provenance, and rights APIs remain available; no provider-credit UI is required.
Item details retain per-item source identifiers, external links, ratings, provider status, and people labels.
Item details omit title, metadata, and artwork rights panels, metadata retrieval dates, and provenance notes. Backend and core records retain that data.
CSS crops posters and people images.
Backend records retain provider provenance; clients invent neither notices nor blanket public-domain claims.
Rights depend on the actual source, jurisdiction, and edition. Check local rights before reuse.
Historical website images remain static illustrations, not evidence of current provider access or universal age suitability.

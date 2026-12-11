<script lang="ts">
  import { shells, type PlaybackState } from '../../../lib/showcase';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();
  const highlightLabels = new Map([
    ['desktop-playing', 'Desktop playback'],
    ['mobile-playing', 'Mobile playback'],
    ['playing', 'Playback with controls'],
    ['desktop-audio-tracks', 'Desktop audio settings'],
    ['tracks', 'Audio and subtitle choices'],
    ['paused', 'Paused']
  ]);
  const shorterLabels = new Map([
    ['Natural preparing state', 'Playback preparation'],
    ['Playing with settled Pause control', 'Playback with controls'],
    ['Playing with fully hidden idle chrome', 'Playback with controls hidden'],
    ['Paused with Play control', 'Paused'],
    ['Expanded session information', 'Session information'],
    ['Subtitles tracks', 'Subtitle choices'],
    ['Natural playback error', 'Playback error'],
    ['Closed player; completed title details', 'Return to title details']
  ]);
  const captureStatuses = { captured: 'Screenshot', unavailable: 'Unavailable in this test', blocked: 'Test blocked', 'not-observed': 'Not observed' };
  const captureReasons = new Map([
    ['Seek completion was verified; transient seeking was not captured.', 'The test confirmed the skip but did not capture the player during it.'],
    ['Browser page screenshots do not reliably capture OS-native select popups; actual DOM choices are recorded with settings evidence.', 'The browser screenshot does not show the system audio menu.'],
    ['No Subtitles selector is exposed for this session.', 'The player did not offer subtitle choices for this test.'],
    ['No Subtitles selector is exposed.', 'The player did not offer subtitle choices for this test.'],
    ['No subtitle selector or Off choice is exposed for this session.', 'The player did not offer a subtitle switch for this test.'],
    ['The real session exposes no discrete choices in this section.', 'The test session did not offer separate subtitle tracks.'],
    ['Normal UI Close and local media teardown observed; provider-side stop confirmation is not exposed in completed title UI.', 'The player closed. The test did not confirm that Jellyfin stopped playback.'],
    ['This player exposes Close player and Back to details to end playback, not a dedicated Stop button.', 'Close player and Back to details end playback. The player has no separate Stop button.'],
    ['No natural playback error was observed; no faults injected.', 'The test did not encounter or simulate a playback error.'],
    ['State was not observed during this bounded journey.', ''],
    ['State was not observed through available normal UI', '']
  ]);

  function playbackRuntime(runtime: string): string {
    if (runtime.startsWith('Playwright Chromium · ')) return runtime.replace('Playwright Chromium', 'Chromium');
    if (/^Android \d+; sdk_/.test(runtime)) return `${runtime.split(';')[0]} emulator`;
    if (runtime.startsWith('Linux container; headless ')) return 'Linux headless desktop';
    return runtime;
  }

  function playbackReason(state: PlaybackState): string | undefined {
    return state.reason ? captureReasons.get(state.reason) ?? state.reason : undefined;
  }

  function playbackLabel(state: PlaybackState): string {
    const browserLabel = /^(desktop|mobile): (.*)$/.exec(state.label);
    if (browserLabel) {
      const browser = browserLabel[1] === 'desktop' ? 'Desktop' : 'Mobile';
      return `${browser}: ${shorterLabels.get(browserLabel[2]) ?? browserLabel[2]}`;
    }
    if (state.id === 'subtitles-off') return 'Subtitles off';
    if (state.id === 'cleanup') return 'Playback cleanup';
    if (state.id === 'seek-before' || state.id === 'seek-after') {
      return state.id === 'seek-before' ? 'Before the 30-second skip' : 'After the 30-second skip';
    }
    if (/^volume-\d+$/.test(state.id)) return `Volume: ${state.id.slice(7)}%`;
    return state.label.charAt(0).toUpperCase() + state.label.slice(1);
  }

  function playbackHighlights(states: PlaybackState[]): PlaybackState[] {
    const captures = states.filter((state) => state.status === 'captured');
    const featured = [...highlightLabels.keys()].flatMap((id) => captures.filter((state) => state.id === id));
    return [...new Set([...featured, ...captures])].slice(0, 3);
  }
</script>

<svelte:head>
  <title>{data.shell.name} screenshots · Screenroom</title>
  <meta
    name="description"
    content={data.shell.flows.some((flow) => flow.playback)
      ? `Earlier Screenroom ${data.shell.name} screenshots and selected Jellyfin playback tests.`
      : `Earlier Screenroom ${data.shell.name} screenshots from an example catalog.`}
  />
</svelte:head>

<header class="page-intro">
  <p><a href="/showcase/">All app screenshots</a></p>
  <h1>{data.shell.name} screenshots</h1>
  <p class="lead">These screenshots show an earlier version of the app. The catalog screenshots use example titles and artwork.</p>
</header>

<nav class="flow-nav" aria-label="Screenshot sections">
  <ul>
    {#each data.shell.flows as flow}
      <li><a href={`#${flow.slug}`}>{flow.name}</a></li>
    {/each}
  </ul>
</nav>

<div class="flows">
  {#each data.shell.flows as flow, flowIndex}
    <section id={flow.slug} aria-labelledby={`${flow.slug}-heading`}>
      <h2 id={`${flow.slug}-heading`}>{flow.name}</h2>
      {#if flow.playback}
        {@const highlights = playbackHighlights(flow.playback.states)}
        <p>{flow.caption} These screenshots come from a playback test and do not establish support across devices.</p>
        {#if flow.playback.outcome === 'blocked'}<p>This run did not demonstrate successful playback.</p>{/if}
        {#if highlights.length}
          <div class="playback-highlights">
            {#each highlights as state (state.id)}
              {@const label = highlightLabels.get(state.id) ?? playbackLabel(state)}
              <figure id={`playback-${state.id}`}>
                <a class="playback-frame" href={state.image} aria-label={`Open ${label.toLowerCase()} screenshot`}>
                  <img src={state.image} alt={label} loading="lazy" />
                </a>
                <figcaption>{label}</figcaption>
              </figure>
            {/each}
          </div>
        {:else}
          <p>No playback screenshots from this run.</p>
        {/if}
        <details class="capture-details">
          <summary>All playback captures and test notes</summary>
          <p>Runtime: {playbackRuntime(flow.playback.runtime)}.</p>
          {#if flow.playback.outcome === 'blocked'}<p>Platform outcome: blocked.</p>{/if}
          <p>Track screenshots show the choices in that test. An image of the closed player does not confirm that Jellyfin completed cleanup.</p>
          <ul>
            {#each flow.playback.states as state}
              {@const reason = playbackReason(state)}
              <li id={highlights.includes(state) ? undefined : `playback-${state.id}`}>
                {#if state.image}
                  <a href={state.image}>{playbackLabel(state)}</a>
                  {#if state.observation?.includes('Native select popup pixels are not asserted.')}
                    <p>The image shows audio settings, not the browser’s audio menu.</p>
                  {:else if state.id !== 'subtitles-off' && (state.observation?.includes('capture-current-selection') || state.observation?.includes('no update issued') || state.observation?.includes('without a redundant request'))}
                    <p>The test captured the current audio choice and did not change it.</p>
                  {:else if state.id === 'subtitles-off'}
                    <p>The screenshot shows subtitles off for this session.</p>
                  {:else if state.id === 'cleanup' && state.observation?.includes('Provider cleanup remains unknown')}
                    <p>Playback stopped in the app. The test did not confirm Jellyfin cleanup.</p>
                  {/if}
                {:else}
                  <strong>{playbackLabel(state)}: {captureStatuses[state.status]}</strong>
                  {#if reason}<p>{reason}</p>{/if}
                {/if}
              </li>
            {/each}
          </ul>
        </details>
      {:else}
        {#if !flow.screenshots.length}<p>{flow.caption}</p>{/if}
        {#if data.shell.slug === 'web' && flow.screenshots.length}
          <nav class="viewport-nav" aria-label={`${flow.name} browser screenshots`}>
            <ul>
              {#each flow.screenshots as screenshot}
                <li><a href={`#${flow.slug}-${screenshot.viewport}`}>{screenshot.label}</a></li>
              {/each}
            </ul>
          </nav>
        {/if}
        <div class="captures">
          {#each flow.screenshots as screenshot, screenshotIndex}
            <figure id={screenshot.viewport ? `${flow.slug}-${screenshot.viewport}` : undefined}>
              {#if screenshot.viewport}<h3>{screenshot.label}</h3>{/if}
              <img
                class="capture-image"
                src={screenshot.src}
                alt={screenshot.alt}
                loading={flowIndex === 0 && screenshotIndex === 0 ? 'eager' : 'lazy'}
              />
              <figcaption>
                <a href={screenshot.src}>Open full {flow.name} screenshot{#if screenshot.viewport} ({screenshot.label.toLowerCase()}){/if}</a>
              </figcaption>
            </figure>
          {/each}
        </div>
      {/if}
    </section>
  {/each}
</div>

<nav class="shell-nav" aria-label="App screenshots">
  <ul>
    {#each shells as shell}
      <li>
        <a href={`/showcase/${shell.slug}/`} aria-current={shell.slug === data.shell.slug ? 'page' : undefined}>
          {shell.name}
        </a>
      </li>
    {/each}
  </ul>
</nav>

<style>
  nav ul { display: flex; flex-wrap: wrap; gap: 0 var(--space-3); margin: 0; padding: 0; list-style: none; }
  nav a { display: inline-block; padding-block: var(--space-1); }
  nav [aria-current='page'] { color: var(--text-primary); font-weight: 600; }
  .flow-nav, .viewport-nav { margin-bottom: var(--space-3); }
  .flows { display: grid; gap: var(--space-5); }
  section { padding-top: var(--space-4); border-top: 1px solid var(--border); }
  section > p { color: var(--text-secondary); }
  .captures { display: grid; gap: var(--space-4); justify-items: start; }
  figure { min-width: 0; margin: 0; }
  .capture-image { display: block; width: auto; height: auto; max-width: 100%; max-height: 80vh; object-fit: contain; }
  figcaption { margin-top: var(--space-1); color: var(--text-secondary); font-size: var(--text-small); }
  .playback-highlights { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); gap: var(--space-3); }
  .playback-frame { display: block; }
  .playback-frame img { display: block; width: 100%; aspect-ratio: 4 / 3; object-fit: contain; background: var(--surface-inset); }
  .capture-details { margin-top: var(--space-4); }
  .capture-details summary { cursor: pointer; }
  .capture-details > p:first-of-type { margin-top: var(--space-2); }
  .capture-details li { margin-bottom: var(--space-1); }
  .capture-details li p { color: var(--text-secondary); margin-bottom: var(--space-2); }
  .shell-nav { margin-top: var(--space-5); border-top: 1px solid var(--border); padding-top: var(--space-3); }
</style>

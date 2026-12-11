<svelte:head>
  <title>Screenroom</title>
  <meta name="description" content="Browse, search, and play movies and TV episodes from Jellyfin with Screenroom. See app screenshots and check download availability." />
</svelte:head>

<div class="container">
  <header class="page-intro">
    <h1>Screenroom</h1>
    <p class="lead">Browse and search your Jellyfin libraries, then play movies and TV episodes with a linked Jellyfin profile.</p>
    <p>Screenroom is in development. This site offers no app downloads.</p>
    <div class="actions">
      <a class="button" href="/showcase/">View app screenshots</a>
      <a class="text-link" href="/download/">Check downloads</a>
    </div>
  </header>

  <figure>
    <a class="preview" href="/showcase/web/" aria-label="View Web app screenshots">
      <img src="/showcase/web/desktop.png" alt="Web Home screen with rows of movie posters and a sidebar." width="1440" height="900" fetchpriority="high" />
    </a>
    <figcaption>Earlier Web Home screen with an example catalog.</figcaption>
  </figure>

  <section class="section" aria-labelledby="screens-title">
    <h2 id="screens-title">Screenshots by platform</h2>
    <dl class="platforms">
      <div><dt>Phones and tablets</dt><dd><a href="/showcase/ios/">iOS</a>, <a href="/showcase/ipados/">iPadOS</a>, <a href="/showcase/android/">Android</a></dd></div>
      <div><dt>Computers</dt><dd><a href="/showcase/macos/">macOS</a>, <a href="/showcase/linux/">Linux</a>, <a href="/showcase/web/">Web</a></dd></div>
      <div><dt>TVs</dt><dd><a href="/showcase/tvos/">tvOS</a>, <a href="/showcase/android-tv/">Android TV</a></dd></div>
    </dl>
  </section>
</div>

<style>
  figure { margin: 0 0 var(--space-5); }
  .preview { display: block; aspect-ratio: 16 / 10; overflow: hidden; border: 1px solid var(--border); }
  .preview img { display: block; width: 100%; height: auto; }
  figcaption { margin-top: var(--space-1); color: var(--text-secondary); font-size: var(--text-small); }
  .platforms { display: grid; grid-template-columns: repeat(3, 1fr); gap: var(--space-3); margin: 0; }
  dt { font-weight: 600; }
  dd { margin: var(--space-1) 0 0; }
  @media (max-width: 640px) { .platforms { grid-template-columns: 1fr; } }
</style>

<svelte:head>
  <title>Documentation · Screenroom</title>
  <meta name="description" content="How the Screenroom server connects to Jellyfin and what the local setup requires." />
</svelte:head>

<div class="container">
  <header class="page-intro">
    <h1>Documentation</h1>
    <p class="lead">This page describes the local Screenroom setup. The project repository contains the build and setup guides.</p>
  </header>
  <div class="prose">
    <section aria-labelledby="backend-title">
      <h2 id="backend-title">Screenroom server</h2>
      <p>The server connects to Jellyfin and indexes selected libraries in PostgreSQL. Its catalog service supplies library, title, and search results to the apps.</p>
      <p>To play a title, link a Jellyfin profile in Screenroom and enable Quick Connect on your Jellyfin server.</p>
      <p>The apps keep preferences on the device. A local user ID selects a Screenroom user; it does not authenticate that user.</p>
    </section>
    <section aria-labelledby="access-title">
      <h2 id="access-title">Access limits</h2>
      <p>The local setup uses a trusted network. Do not expose it to the public internet.</p>
      <p>The public deployment design uses one hostname for the catalog, user, and playback services. Each service needs its own authentication checks.</p>
      <p>The local setup does not supply those checks. A private network or authentication at the proxy does not replace them.</p>
    </section>
  </div>
</div>

<svelte:head>
  <title>About Screenroom</title>
  <meta name="description" content="What Screenroom does, how it works with Jellyfin, and what it does not support." />
</svelte:head>

<div class="container">
  <header class="page-intro">
    <h1>About Screenroom</h1>
    <p class="lead">Screenroom is an independent project. It lets you find and play movies and TV episodes from Jellyfin.</p>
  </header>
  <div class="prose">
    <section aria-labelledby="native-title">
      <h2 id="native-title">Apps</h2>
      <p>Screenroom has apps for Apple devices, Android, Android TV, Linux, and the web.</p>
      <p>In the apps, you can browse libraries, search for titles, and view title details. Link your Jellyfin profile to play movies and episodes.</p>
    </section>
    <section aria-labelledby="direction-title">
      <h2 id="direction-title">How it works</h2>
      <p>A Screenroom server indexes the selected libraries from your Jellyfin server. The apps use Screenroom for search and playback and keep preferences on your device.</p>
      <p>The apps require a Screenroom server. This static website does not connect to one and is not the Web app.</p>
      <p>See the <a href="/docs/#backend-title">server setup and access limits</a>.</p>
    </section>
    <section aria-labelledby="today-title">
      <h2 id="today-title">Current limits</h2>
      <p>Screenroom does not support other media providers, live TV, casting, or offline media downloads. Screenroom does not authenticate users for public access.</p>
      <p>The <a href="/showcase/">showcase</a> documents earlier app screens and individual Jellyfin playback tests.</p>
    </section>
  </div>
</div>

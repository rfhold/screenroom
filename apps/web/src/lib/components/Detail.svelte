<script lang="ts">
  import Poster from './Poster.svelte';
  import People from './People.svelte';
  import Icon from './Icon.svelte';
  import PlayerIcon from './PlayerIcon.svelte';
  import type { Item, PersonCredit } from '../core/models';
  import type { Snippet } from 'svelte';
  import Activity from './Activity.svelte';
  import Devices from './Devices.svelte';
  import type { Account } from '../core/account';
  let { item, onPlay, personLink, onWatch, watchBusy, watchStatus, watchPending, watchSuccess, children, account }: {
    account?: Account;
    item: Item; personLink: (person: PersonCredit) => string; onPlay?: (fromStart?: boolean) => void;
    onWatch?: (item: Item, watched: boolean) => void; watchBusy?: boolean; watchStatus?: string;
    watchPending?: boolean; watchSuccess?: boolean; children?: Snippet;
  } = $props();
  const resume = $derived(!!item.progress && item.progress < 100);
  const parent = $derived(item.kind === 'Season' || item.kind === 'Series');
  const episodic = $derived(item.kind === 'Season' || item.kind === 'Episode');
  const watched = $derived(watchSuccess ?? item.watched);
  const watchLabel = $derived(`Mark ${parent ? 'all ' : ''}${watched ? 'unwatched' : 'watched'}`);
  const metadata = $derived([...new Set([
    item.kind === 'Season' ? '' : item.kind, item.year || '', item.runtime, ...item.meta.split(' · '),
    item.kind === 'Episode' && item.releaseDate ? `Aired ${item.releaseDate}` : ''
  ].filter(Boolean).map(String))].join(' · '));
  const links = $derived(item.providers.flatMap(({ provider, url }) => {
    if (provider.toLowerCase() === 'imdb' && /^https:\/\/www\.imdb\.com\/title\/tt\d+\/?$/.test(url))
      return [{ url, name: 'IMDb', icon: '/imdb.svg', width: 47 }];
    if (provider.toLowerCase() === 'tmdb' && /^https:\/\/www\.themoviedb\.org\/(?:movie|tv)\/\d+\/?$/.test(url))
      return [{ url, name: 'TMDB', icon: '/tmdb.svg', width: 75 }];
    return [];
  }));
  const score = $derived(item.rating ? item.rating.count === 0 ? 'Unrated' : `${item.rating.value.toFixed(1)}/${item.rating.scale}` : '—');
</script>

<article class="detail" aria-label={`${item.title} details`}>
  <div class="detail-header" class:episodic class:parent={parent && !episodic} class:plain={parent && !episodic && !item.artwork}>
    {#if episodic || !parent || item.artwork}<div class="art"><Poster {item} detail landscape={episodic} /></div>{/if}
    <div class="identity">
      <h1>{item.title}</h1>
      {#if metadata}<p class="muted">{metadata}</p>{/if}
      {#if links.length || item.rating}
        <div class="references">
          {#each links as link}
            <a class="dot-focus" href={link.url} target="_blank" rel="noopener noreferrer" aria-label={`View on ${link.name} (opens a new tab)`}>
              <img src={link.icon} width={link.width} alt={link.name} /><Icon name="external" size={14}/>
            </a>
          {/each}
          {#if item.rating}
            <span>{item.rating.provider} {score}{item.rating.count != null ? ` · ${item.rating.count.toLocaleString('en-US')} votes` : ''}{item.rating.retrievedAt ? ` · ${item.rating.retrievedAt.slice(0, 10)}` : ''}</span>
          {/if}
        </div>
      {/if}
    </div>
    {#if item.kind !== 'Collection'}
      <div class="actions">
        {#if onWatch}
          <button class="watch" class:known={watched} class:failure={!!watchStatus && watchSuccess === undefined && !watchPending}
            aria-label={watchLabel} title={watchStatus || watchLabel} aria-busy={watchPending}
            aria-disabled={watchBusy} onclick={() => !watchBusy && onWatch?.(item, !watched)}>
            {#if watchPending}<Activity />
            {:else if watchStatus && watchSuccess === undefined}<Icon name="warning" />
            {:else if watched}<Icon name="check" />
            {:else}<Icon name="eye" />{/if}
          </button>
        {/if}
        {#if !parent}
          <button data-entry data-action="play" class="primary" disabled={watchBusy} onclick={() => onPlay?.()}><PlayerIcon name="play" size={25}/>{resume ? 'Resume' : 'Play'}</button>
          {#if account}{#key item.id}<Devices {account} itemId={item.id} title={item.title} />{/key}{/if}
          {#if resume || item.progress == null}
            <button data-action="beginning" aria-label="Start over" title="Start over" disabled={watchBusy} onclick={() => onPlay?.(true)}><Icon name="refresh"/></button>
          {/if}
          {#if resume}
            <span class="sr-only">{item.progress}% complete</span>
          {/if}
        {/if}
        {#if onWatch}<span class="result" role="status">{watchPending ? 'Updating…' : watchStatus ?? ''}</span>{/if}
      </div>
    {/if}
    {#if item.overview}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (remote keys scroll long synopses) -->
      <p class="synopsis" tabindex={episodic ? 0 : undefined} role={episodic ? 'region' : undefined} aria-label={episodic ? 'Synopsis' : undefined}>{item.overview}</p>
    {/if}
    {#if item.kind === 'Collection'}<p class="muted synopsis">The catalog doesn’t list the titles in this collection.</p>{/if}
  </div>
  {@render children?.()}
  {#if item.crew.length}<People title="Crew" people={item.crew} {personLink} />{/if}
  {#if item.cast.length}<People title="Cast" people={item.cast} {personLink} />{/if}
</article>

<style>
  .detail { container-type: inline-size; }
  .detail-header {
    position: relative; display: grid; align-items: center;
    grid-template-columns: 32% minmax(0, 1fr); gap: 1.25rem var(--gap);
  }
  .art { align-self: start; }
  h1 { font-size: clamp(1.5rem, 4.5cqw, 3.25rem); }
  p { margin: 0; }
  .muted { font-size: clamp(.875rem, 2cqw, 1rem); margin-top: .75rem; }
  .actions, .synopsis { grid-column: 1 / -1; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: .75rem; }
  .actions button { flex: none; min-width: var(--button-height); padding-inline: .5rem; font-size: 1rem; }
  .actions button[aria-disabled="true"] { opacity: .6; cursor: wait; }
  .result { flex-basis: 100%; min-height: 1.5em; line-height: 1.3; }
  .actions .primary { min-width: 7rem; font-weight: 700; }
  .actions .primary:not(:focus-visible), .actions .known:not(:focus-visible) { color: #19160f; background: var(--selection); }
  .actions .failure { color: var(--problem); }
  .synopsis { max-width: 68ch; font-size: clamp(1rem, 1.6cqw, 1.125rem); line-height: 1.6; color: var(--soft); }
  .actions span, .references { color: var(--muted); font-size: .9375rem; }
  .references { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem; overflow-wrap: anywhere; }
  a { display: inline-flex; align-items: center; gap: .375rem; min-height: 48px; padding-inline: .375rem; border-radius: .5rem; color: inherit; }
  .parent { gap: .875rem var(--gap); margin-bottom: 2rem; }
  .parent h1 { font-size: clamp(1.5rem, 4cqw, 2.5rem); }
  .parent .synopsis { font-size: 1rem; color: var(--muted); }
  .parent.plain { display: flex; flex-direction: column; align-items: start; }
  .episodic { grid-template-columns: minmax(0, 1fr); grid-template-rows: min(52cqw, 14rem) 8rem 5rem auto; gap: .75rem; margin-bottom: 1rem; }
  .episodic .art { height: 100%; }
  .episodic .art :global(.poster), .episodic .art :global(.art) { height: 100%; aspect-ratio: auto; }
  .episodic .identity, .episodic .synopsis { align-self: stretch; overflow: auto; scrollbar-width: thin; }
  .episodic .identity { padding: .25rem; }
  .episodic .muted { margin-top: .4rem; }
  .episodic .actions { grid-row: 4; gap: .5rem; align-self: start; }
  .episodic .synopsis { grid-row: 3; }
  .episodic h1 { font-size: clamp(1.5rem, 3cqw, 2.5rem); }
  @container (min-width: 40rem) {
    .detail-header { grid-template-columns: min(28%, 222px) minmax(0, 1fr); column-gap: 3cqw; row-gap: 1rem; }
    .art { grid-row: 1 / 4; }
    .identity { padding-top: 1rem; align-self: end; }
    .parent { grid-template-columns: min(20%, 10rem) minmax(0, 1fr); grid-template-rows: min-content min-content min-content; align-content: center; column-gap: 3cqw; }
    .parent .identity { padding-top: 0; align-self: start; }
    .parent .art { grid-row: 1 / 4; }
    .actions, .synopsis { grid-column: 2; }
    .actions .primary { padding-inline: 1.25rem; }
    .synopsis { align-self: start; }
    .episodic { grid-template-columns: 35% minmax(0, 1fr); grid-template-rows: 10rem 5.5rem auto; column-gap: 3cqw; }
    .episodic .art { grid-row: 1 / 3; }
    .episodic .synopsis { grid-row: 2; }
    .episodic .actions { grid-row: 3; grid-column: 1 / -1; }
  }
</style>

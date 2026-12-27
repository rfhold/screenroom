<script lang="ts">
  import type { PersonCredit } from '../core/models';
  import { rememberPerson } from '../core/view-history';
  import Portrait from './Portrait.svelte';
  import Icon from './Icon.svelte';
  let { title, people, personLink }: { title: string; people: PersonCredit[]; personLink: (person: PersonCredit) => string } = $props();
  const id = $props.id();
  let row: HTMLDivElement;
  let width = $state(0);
  let scrollWidth = $state(0);
  let offset = $state(0);
  function move(direction: number) {
    row.scrollBy({ left: direction * width * .8, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
  }
  $effect(() => { if (people.length && width) scrollWidth = row.scrollWidth; });
</script>

<section data-view={title} aria-labelledby={id}>
  <header>
    <h2 {id}>{title}</h2>
    {#if scrollWidth > width + 1}
      <div data-scroll-buttons>
        <button class="icon-button" aria-label={`Previous ${title}`} aria-disabled={offset <= 1} onclick={() => move(-1)}><Icon name="left" /></button>
        <button class="icon-button" aria-label={`More ${title}`} aria-disabled={offset + width >= scrollWidth - 1} onclick={() => move(1)}><Icon name="right" /></button>
      </div>
    {/if}
  </header>
  <div class="poster-row" bind:this={row} bind:clientWidth={width} onscroll={() => offset = row.scrollLeft}>
    {#each people as person}
      <a class="dot-focus" href={personLink(person)} onclick={() => rememberPerson(person)}>
        <Portrait {person} />
        <strong>{person.name}</strong>
        {#if person.role}<span>{person.role}</span>{/if}
        {#if person.artwork?.type === 'character still'}<small>Character still</small>{/if}
      </a>
    {/each}
  </div>
</section>

<style>
  section { margin: 1.5rem 0; }
  header { display: flex; align-items: center; justify-content: space-between; min-height: 48px; margin-bottom: .5rem; }
  h2 { margin: 0; font-size: clamp(1.3rem, 2vw, 1.625rem); }
  .poster-row { display: flex; gap: 22px; overflow-x: auto; scrollbar-width: none; padding: 7px; margin-inline: -7px; scroll-padding: 7px; overscroll-behavior-x: contain; }
  a { display: flex; flex-direction: column; align-items: start; gap: .25rem; flex: 0 0 149px; min-width: 0; padding: 6px; border-radius: 9px; text-decoration: none; line-height: 1.35; }
  a:hover { background: var(--unlit), var(--raised); }
  strong { font-size: 1.0625rem; font-weight: 550; margin-top: .375rem; }
  span, small { color: var(--soft); }
  @media (max-width: 44rem) {
    .poster-row { gap: 10px; }
    a { flex-basis: 117px; --portrait: 84px; }
    strong, span { font-size: .875rem; }
  }
</style>

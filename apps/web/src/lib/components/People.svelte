<script lang="ts">
  import type { PersonCredit } from '../core/models';
  import RemoteImage from './RemoteImage.svelte';
  let { title, people }: { title: string; people: PersonCredit[] } = $props();
  const initials = (name: string) => name.trim().split(/\s+/).slice(0, 2).map(n => Array.from(n)[0]).join('');
  let expanded = $state(false);
  const visible = $derived(expanded ? people : people.slice(0, 8));
</script>

<section aria-label={title}>
  <header>
    <h2>{title}</h2>
    {#if people.length > 8}
      <button aria-expanded={expanded} aria-controls={`credits-${title}`} onclick={() => expanded = !expanded}>
        {expanded ? 'Show fewer' : `Show all ${people.length}`}
      </button>
    {/if}
  </header>
  <ul id={`credits-${title}`}>
    {#each visible as person}
      <li>
        <div class="portrait" aria-hidden="true">
          {#if person.artwork}
            <RemoteImage art={person.artwork} lazy><span class="initials">{initials(person.name)}</span></RemoteImage>
          {:else}<span class="initials">{initials(person.name)}</span>{/if}
        </div>
        <strong>{person.name}</strong>
        {#if person.role}<span>{person.role}</span>{/if}
        {#if person.artwork?.type === 'character still'}<small>Character still</small>{/if}
      </li>
    {/each}
  </ul>
</section>

<style>
  section { margin-top: 2.5rem; }
  header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; margin-bottom: 1rem; }
  h2 { margin: 0; }
  button { font-size: .875rem; }
  ul { list-style: none; display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 8rem), 1fr)); gap: 1.5rem var(--gap); padding: 0; margin: 0; }
  li { min-width: 0; }
  .portrait { width: 100%; aspect-ratio: 1; border-radius: .75rem; background: var(--raised); }
  strong, span, small { display: block; overflow-wrap: anywhere; }
  .initials { display: grid; place-items: center; height: 100%; font-size: 1.75rem; }
  strong { font-size: .9375rem; line-height: 1.4; margin-top: .625rem; }
  span, small { color: var(--muted); font-size: .875rem; margin-top: .125rem; }
  @container (max-width: 40rem) {
    li { display: grid; grid-template-columns: 2.75rem minmax(0, 1fr); column-gap: .625rem; }
    .portrait { grid-row: 1 / 4; border-radius: 50%; }
    .initials { font-size: 1rem; }
    strong { margin: 0; }
  }
</style>

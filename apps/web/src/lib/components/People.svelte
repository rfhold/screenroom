<script lang="ts">
  import type { PersonCredit } from '../core/models';
  import RemoteImage from './RemoteImage.svelte';
  let { title, people }: { title: string; people: PersonCredit[] } = $props();
  const initials = (name: string) => name.trim().split(/\s+/).slice(0, 2).map(n => Array.from(n)[0]).join('');
</script>

<section>
  <h2>{title}</h2>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard access to the scrolling row.) -->
  <div class="row" role="region" tabindex="0" aria-label={title}>
  <ul>
    {#each people as person}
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
  </div>
</section>

<style>
  section { margin-top: 2rem; }
  h2 { margin: 0 0 .5rem; }
  .row { overflow-x: auto; scrollbar-width: none; padding: .75rem; margin-inline: -.75rem; border-radius: 1rem; scroll-margin-block: 3.5rem 1rem; overscroll-behavior-x: contain; }
  ul { list-style: none; display: grid; grid-auto-flow: column; grid-auto-columns: 7.5rem; justify-content: start; gap: var(--gap); padding: 0; margin: 0; }
  li { min-width: 0; }
  .portrait { width: 100%; aspect-ratio: 1; border-radius: .625rem; background: var(--unlit), var(--raised); }
  strong, span, small { display: block; overflow-wrap: anywhere; }
  .initials { display: grid; place-items: center; height: 100%; margin: 0; font-size: 1.5rem; }
  strong { font-size: .9375rem; font-weight: 500; line-height: 1.4; margin-top: .5rem; }
  span, small { color: var(--muted); font-size: .875rem; margin-top: .125rem; }
</style>

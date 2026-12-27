<script lang="ts">
  import type { PersonCredit } from '../core/models';
  import RemoteImage from './RemoteImage.svelte';
  let { person }: { person: Pick<PersonCredit, 'name' | 'artwork'> } = $props();
  const initials = $derived(person.name.trim().split(/\s+/).slice(0, 2).map(n => Array.from(n)[0]).join(''));
</script>

<span class="portrait" aria-hidden="true">
  {#if person.artwork}
    <RemoteImage art={person.artwork} lazy><span class="initials">{initials}</span></RemoteImage>
  {:else}<span class="initials">{initials}</span>{/if}
</span>

<style>
  .portrait { display: block; flex: none; width: var(--portrait, 104px); aspect-ratio: 1; border-radius: 50%; overflow: hidden; background: var(--dots), var(--raised); }
  .portrait :global(img) { object-position: center 26%; }
  .initials { display: grid; place-items: center; height: 100%; font-size: min(1.5rem, calc(var(--portrait, 104px) * .38)); text-shadow: var(--halo); }
</style>

<script lang="ts">
  /** Grey blocks where content will be. One glint crosses all of them together. */
  let { shape, label = 'Loading' }: { shape: 'shelves' | 'grid' | 'detail' | 'rows'; label?: string } = $props();
</script>

<div class="waiting {shape}">
  {#if label}<p class="sr-only" role="status">{label}</p>{/if}
  {#if shape === 'shelves'}
    {#each [6, 12] as count, row}
      <span class="block title"></span>
      <div class="cards" class:wide={!row}>{#each { length: count }}<span class="block"></span>{/each}</div>
    {/each}
  {:else if shape === 'grid'}
    <div class="grid">{#each { length: 12 }}<div><span class="block poster-shape"></span><span class="block line"></span></div>{/each}</div>
  {:else if shape === 'detail'}
    <span class="block poster-shape"></span>
    <div class="lines"><span class="block title"></span>{#each [30, 90, 84, 60] as width}<span class="block line" style:width={`${width}%`}></span>{/each}
      <span class="block actions"></span>
    </div>
    <div class="cards">{#each { length: 8 }}<span class="block"></span>{/each}</div>
  {:else}
    {#each [38, 28, 46, 32] as width}<div class="row"><span class="block line" style:width={`${width}%`}></span><span class="block line"></span></div>{/each}
  {/if}
</div>

<style>
  .waiting { animation: appear .22s .12s both; }
  .block { position: relative; display: block; overflow: hidden; border-radius: .375rem; background: rgb(158 166 184 / .06); }
  .block::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(100deg, rgb(158 166 184 / .3) 38%, rgb(179 199 230 / .9) 50%, rgb(158 166 184 / .3) 62%) fixed 0 0 / 200vw 100vh;
    mask: radial-gradient(circle, #000 1.6px, transparent 2px) 50% / 7px 7px;
    animation: glint 1.6s linear infinite;
  }
  .title { width: min(12rem, 100%); height: 1.5rem; margin: .5rem 0 1.25rem; }
  .actions { height: var(--button-height); width: min(12rem, 100%); margin-top: 1rem; }
  .detail .cards { grid-column: 1 / -1; }
  .detail .cards .block { width: clamp(10rem, 24vw, 17rem); aspect-ratio: 16 / 9; }
  .line { width: 70%; height: 1rem; margin-top: .75rem; }
  .poster-shape { aspect-ratio: 2 / 3; }
  .cards { display: flex; gap: var(--gap); overflow: hidden; margin-bottom: 2rem; }
  .cards .block { flex: none; width: var(--card); aspect-ratio: 2 / 3; }
  .cards.wide .block { width: min(22rem, 85%); height: 11.5rem; aspect-ratio: auto; }
  .detail { display: grid; grid-template-columns: min(28%, 20rem) minmax(0, 1fr); gap: 1.25rem 4vw; align-items: center; }
  .rows .row { display: flex; justify-content: space-between; padding: .75rem 0; }
  .rows .row .line { margin: 0; }
  .rows .row .line:last-child { width: 6rem; }
  @keyframes appear { from { opacity: 0; } }
  @keyframes glint { from { background-position: -150vw 0; } to { background-position: 50vw 0; } }
  @media (prefers-reduced-motion: reduce) { .waiting { animation: none; } .block::after { animation: none; background: rgb(158 166 184 / .35); } }
</style>

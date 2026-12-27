<script module lang="ts">
  import { glyphs } from './DotText.svelte';
  type Symbol = 'back' | 'play' | 'pause' | 'rewind' | 'forward' | 'volume' | 'muted' | 'fullscreen' | 'shrink' | 'settings' | 'close' | 'subtitles' | 'search';
  function matrix(name: Symbol) {
    const dots = new Set<number>();
    const dot = (x: number, y: number) => dots.add(Math.round(y) * 20 + Math.round(x));
    function line(x: number, y: number, u: number, v: number) {
      const count = Math.max(Math.abs(u - x), Math.abs(v - y), 1);
      for (let i = 0; i <= count; i++) dot(x + (u - x) * i / count, y + (v - y) * i / count);
    }
    function box(x: number, y: number, w: number, h: number) {
      line(x, y, x + w, y); line(x, y, x, y + h);
      line(x + w, y, x + w, y + h); line(x, y + h, x + w, y + h);
    }
    switch (name) {
      case 'forward': case 'rewind': {
        const direction = name === 'forward' ? -1 : 1;
        for (let i = 0; i <= 34; i++) {
          const angle = -Math.PI / 2 + i * .135;
          dot(9 + direction * 8 * Math.cos(angle), 10 + 8 * Math.sin(angle));
        }
        line(9, 2, 9 + 2 * direction, 0); line(9, 2, 9 + 2 * direction, 4);
        [3, 0].forEach((digit, index) => glyphs[digit].forEach((row, y) => {
          for (let x = 0; x < 5; x++) if (row & (16 >> x)) dot(x + 4 + index * 6, y + 7);
        }));
        break;
      }
      case 'pause': for (const x of [3, 4, 5, 11, 12, 13]) line(x, 2, x, 14); break;
      case 'back': line(1, 8, 15, 8); line(1, 8, 7, 2); line(1, 8, 7, 14); break;
      case 'close': line(2, 2, 14, 14); line(2, 14, 14, 2); break;
      case 'search':
        for (let i = 0; i < 32; i++) dot(6 + 5 * Math.cos(i * Math.PI / 16), 6 + 5 * Math.sin(i * Math.PI / 16));
        line(10, 10, 15, 15); break;
      case 'subtitles': box(0, 2, 16, 12); line(3, 8, 6, 8); line(9, 8, 13, 8); line(4, 11, 12, 11); break;
      case 'muted': case 'volume':
        for (let x = 1; x < 9; x++) { const n = Math.max(2, x - 2); line(x, 8 - n, x, 8 + n); }
        if (name === 'muted') { line(11, 6, 15, 10); line(11, 10, 15, 6); }
        else for (const x of [11, 14]) for (let y = 9 - x; y <= x - 9; y++) dot(x + 1 - y * y / (x - 6), 8 + y);
        break;
      case 'settings':
        for (const y of [3, 8, 13]) {
          const x = y === 8 ? 11 : 5;
          line(1, y, x - 3, y); line(x + 3, y, 15, y); box(x - 1, y - 1, 2, 2);
        }
        break;
      case 'fullscreen': case 'shrink':
        for (const x of [1, 15]) for (const y of [2, 14]) {
          const u = x + (x < 8 ? 5 : -5), v = y + (y < 8 ? 5 : -5);
          const a = name === 'shrink' ? u : x, b = name === 'shrink' ? v : y;
          line(a, y, a, v); line(x, b, u, b);
        }
        break;
    }
    return Array.from(dots, value => [value % 20 + .5, Math.floor(value / 20) + .5]);
  }
</script>

<script lang="ts">
  let { name, size = 30 }: { name: Symbol; size?: number } = $props();
  const jump = $derived(name === 'forward' || name === 'rewind');
</script>

<svg aria-hidden="true" width={size} height={size} viewBox={name === 'play' ? '12 12 104 104' : jump ? '0 0 19 19' : '0 0 17 17'} fill="currentColor">
  {#if name === 'play'}
    {#each { length: 5 } as _, i}
      {#each { length: 5 - i } as _, j}
        <circle cx={28 + 20 * i} cy={64 + 14 * (j - 2 + i / 2)} r="6.2" fill={i === 4 ? '#ff7a69' : '#faf5eb'} />
      {/each}
    {/each}
  {:else}
    {#each matrix(name) as [x, y]}<circle cx={x} cy={y} r={jump ? .46 : .405}/>{/each}
  {/if}
</svg>

<style>svg { display: block; flex: none; filter: drop-shadow(0 1px 2px #000); }</style>

<script module lang="ts">
  // Digits on a 5 by 7 grid, one number a row, highest bit on the left.
  export const glyphs: Record<string, number[]> = {
    0: [14, 17, 19, 21, 25, 17, 14], 1: [4, 12, 4, 4, 4, 4, 14], 2: [14, 17, 1, 2, 4, 8, 31],
    3: [30, 1, 1, 14, 1, 1, 30], 4: [2, 6, 10, 18, 31, 2, 2], 5: [31, 16, 30, 1, 1, 17, 14],
    6: [6, 8, 16, 30, 17, 17, 14], 7: [31, 1, 2, 4, 8, 8, 8], 8: [14, 17, 17, 14, 17, 17, 14],
    9: [14, 17, 17, 15, 1, 2, 12], '%': [24, 25, 2, 4, 8, 19, 3]
  };
</script>

<script lang="ts">
  /** Digits, colons, spaces and percent signs drawn as dots. */
  let { text, height = 2.25 }: { text: string; height?: number } = $props();
  const drawing = $derived.by(() => {
    const lit: number[][] = [], unlit: number[][] = [];
    let left = 0;
    for (const letter of text) {
      if (letter === ':') { lit.push([left + .5, 2.5], [left + .5, 4.5]); left += 2; continue; }
      const rows = glyphs[letter];
      if (!rows) { left += 2; continue; }
      for (const [y, bits] of rows.entries()) for (let x = 0; x < 5; x++) (bits >> (4 - x) & 1 ? lit : unlit).push([left + x + .5, y + .5]);
      left += 6;
    }
    return { lit, unlit, width: Math.max(1, left - 1) };
  });
</script>

<span class="dot-text"><span class="sr-only">{text}</span>
  <svg aria-hidden="true" viewBox={`0 0 ${drawing.width} 7`} style:height={`${height}rem`} style:width={`${height * drawing.width / 7}rem`}>
    {#each drawing.unlit as [x, y]}<circle cx={x} cy={y} r=".14" opacity=".22" />{/each}
    {#each drawing.lit as [x, y]}<circle cx={x} cy={y} r=".38" />{/each}
  </svg>
</span>

<style>
  .dot-text { position: relative; display: inline-block; line-height: 0; }
  svg { display: block; max-width: 100%; fill: currentColor; }
</style>

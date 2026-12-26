<script lang="ts">
  import { paths } from './Icon.svelte';
  /** A large icon sampled into fine dots. */
  let { name, size = 120, tone = '#faf5eb' }: { name: keyof typeof paths; size?: number; tone?: string } = $props();
  const pitch = 4;
  function draw(canvas: HTMLCanvasElement) {
    const count = Math.floor(size / pitch), scale = Math.max(1, devicePixelRatio || 1);
    const sample = Object.assign(document.createElement('canvas'), { width: count, height: count }).getContext('2d', { willReadFrequently: true });
    canvas.width = canvas.height = Math.round(size * scale);
    const context = canvas.getContext('2d');
    if (!sample || !context) return;
    sample.scale(count / 24, count / 24);
    sample.lineWidth = 2; sample.lineCap = sample.lineJoin = 'round';
    sample.stroke(new Path2D(paths[name]));
    const pixels = sample.getImageData(0, 0, count, count).data;
    context.scale(scale, scale);
    context.fillStyle = tone;
    for (let index = 0; index < count * count; index++) {
      const alpha = pixels[index * 4 + 3] / 255;
      context.globalAlpha = .1 + .85 * alpha;
      context.beginPath();
      context.arc((index % count + .5) * pitch, (Math.floor(index / count) + .5) * pitch, pitch * (.14 + .24 * alpha), 0, 7);
      context.fill();
    }
  }
</script>

{#key `${name} ${size} ${tone}`}<canvas aria-hidden="true" use:draw style:width={`${size}px`}></canvas>{/key}

<style>canvas { display: block; max-width: 100%; aspect-ratio: 1; }</style>

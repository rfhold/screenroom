<script lang="ts">
  /** Three columns of dots that take turns to light up. */
  let { label = '' }: { label?: string } = $props();
</script>

<span class="activity" role={label ? 'img' : undefined} aria-label={label || undefined} aria-hidden={!label}><i></i><i></i><i></i></span>

<style>
  .activity { display: inline-flex; flex: none; gap: 2px; color: var(--system); }
  i { width: 5px; height: 15px; background: radial-gradient(circle, currentColor 1.7px, transparent 2.2px) 0 0 / 5px 5px; }
  @media (prefers-reduced-motion: no-preference) {
    i { opacity: .3; animation: turn 1.4s infinite; }
    i:nth-child(2) { animation-delay: .2s; }
    i:nth-child(3) { animation-delay: .4s; }
  }
  @keyframes turn { 0%, 60%, 100% { opacity: .3; } 25% { opacity: 1; } }
</style>

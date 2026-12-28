<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  let { title, close, busy = false, children }: {
    title: string; close: () => void; busy?: boolean; children: Snippet;
  } = $props();
  const id = $props.id();
  function show(dialog: HTMLDialogElement) {
    const trigger = document.activeElement;
    dialog.showModal();
    dialog.querySelector<HTMLElement>('input, select')?.focus();
    return { destroy() {
      dialog.close();
      queueMicrotask(() => {
        if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus({ preventScroll: true });
      });
    } };
  }
</script>

<dialog use:show data-sheet aria-labelledby={id} aria-busy={busy}
  oncancel={event => { event.preventDefault(); if (!busy) close(); }}>
  <header>
    <h2 {id}>{title}</h2>
    <button class="icon-button" aria-label="Close" disabled={busy} onclick={close}><Icon name="close" /></button>
  </header>
  {@render children()}
</dialog>

<style>
  dialog { width: min(28rem, calc(100% - 2rem)); max-height: calc(100dvh - 2rem); padding: 1.25rem;
    background: var(--surface); color: var(--text); border: 1px solid var(--border); border-radius: 1rem;
    overscroll-behavior: contain; overflow-wrap: anywhere; }
  dialog::backdrop { background: #000c; }
  header { display: flex; gap: .75rem; align-items: center; justify-content: space-between; margin-bottom: .75rem; }
  h2 { margin: 0; }
  dialog :global(form), dialog :global(form label) { display: grid; gap: .5rem; min-width: 0; }
  dialog :global(form) { gap: 1rem; }
  dialog :global(form p) { margin: 0; color: var(--soft); }
  dialog :global(form button:last-child) { background: var(--selection); color: var(--background); text-shadow: none; }
  dialog :global([role="alert"]) { color: var(--problem); }
</style>

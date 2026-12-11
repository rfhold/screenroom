<script lang="ts">
  let { children } = $props();
</script>

<div class="showcase container">{@render children()}</div>

<style>
  .showcase { padding-bottom: var(--space-5); overflow-wrap: anywhere; }
</style>

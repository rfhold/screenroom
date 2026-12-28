<script lang="ts">
  import SignIn from '../lib/components/SignIn.svelte';
  import { page } from '$app/state';
  import '../lib/theme.css';
  let { children } = $props();
</script>

{#if page.route.id !== null}<SignIn />{/if}
{@render children()}

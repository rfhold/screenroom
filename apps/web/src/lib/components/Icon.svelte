<script module lang="ts">
  export const paths = {
    devices: 'M13 17H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h15a2 2 0 0 1 2 2v2M9 17v4m-4 0h8m3-11h6v11h-6Z',
    pair: 'M3 3h6v6H3ZM15 3h6v6h-6ZM3 15h6v6H3Zm12 0h2v2h-2Zm6 0v3m-6 3h6',
    edit: 'm4 15 12-12 5 5L9 20l-6 1Zm9-9 5 5',
    logout: 'M11 4H4v16h7m-1-8h12m-5-5 5 5-5 5',
    shows: 'M7 2l5 5 5-5M4 7h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V9q0-2 2-2Z',
    collections: 'm2 7 10-5 10 5-10 5ZM2 12l10 5 10-5M2 17l10 5 10-5',
    eye: 'M2 12q10-16 20 0-10 16-20 0ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    check: 'M4 12l5 5L20 6',
    home: 'M3 10 12 2.75 21 10v9a2 2 0 0 1-2 2h-4v-7H9v7H5a2 2 0 0 1-2-2Z',
    search: 'M17.5 10.5a7 7 0 1 1-14 0 7 7 0 0 1 14 0ZM16 16l5 5',
    libraries: 'M4 4v16M9 4v16M14 5l3.5-1 4 15-3.5 1Z',
    profile: 'M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 0 1 19 0ZM15.25 9.5a3.25 3.25 0 1 1-6.5 0 3.25 3.25 0 0 1 6.5 0ZM5.5 18.8a7.5 7.5 0 0 1 13 0',
    maintenance: 'M14 4a5.8 5.8 0 0 0-1.7 6L3.6 18.6a1.9 1.9 0 0 0 2.8 2.7l8.5-8.6a5.8 5.8 0 0 0 7-7L18 9.5 15 6.5 18.8 2.7A5.8 5.8 0 0 0 14 4Z',
    refresh: 'M20 11a8 8 0 1 0-2 6.5M20 5.5V11h-5.5',
    back: 'M20 12H4m7-7-7 7 7 7',
    left: 'm14.5 5-7 7 7 7',
    right: 'm9.5 5 7 7-7 7',
    down: 'm5 9 7 7 7-7',
    close: 'M5 5l14 14M5 19 19 5',
    menu: 'M3.5 6h17M3.5 12h17M3.5 18h17',
    sidebar: 'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM9 4v16',
    filter: 'M3 7h3m6 0h9M3 17h10m6 0h2M12 7a3 3 0 1 1-6 0 3 3 0 0 1 6 0ZM19 17a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
    external: 'M14 4h6v6m0-6L10 14M9 5H5a1 1 0 0 0-1 1v13a1 1 0 0 0 1 1h13a1 1 0 0 0 1-1v-4',
    film: 'M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2ZM7 3v18M17 3v18M3 12h18M3 7.5h4M3 16.5h4M17 7.5h4M17 16.5h4',
    warning: 'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM12 7.5v5m0 3.5v.1'
  };
</script>

<script lang="ts">
  let { name, size = 22 }: { name: keyof typeof paths; size?: number } = $props();
</script>

<svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d={paths[name]} />
</svg>

<style>
  svg { flex: none; }
</style>

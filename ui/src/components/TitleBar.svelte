<script lang="ts">
  import Logo from './Logo.svelte';
  import WindowButtons from './WindowButtons.svelte';

  let { title, fixed = false }: { title: string; fixed?: boolean } = $props();
</script>

<header data-tauri-drag-region>
  <Logo />
  <h1 data-tauri-drag-region>{title}</h1>
  <WindowButtons {fixed} />
</header>

<style>
  header {
    display: flex;
    align-items: center;
    flex: none;
    height: 36px;
    padding-left: 14px;
    background: var(--panel);
  }

  h1 {
    flex: 1;
    padding-left: 9px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }
</style>

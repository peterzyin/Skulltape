<script lang="ts">
  import logo from '../assets/logo.svg';

  let { size = 20 }: { size?: number } = $props();
</script>

<!-- The name always stands beside it, or in the taskbar. -->
<img src={logo} alt="" width={size} height={size} draggable="false" data-tauri-drag-region />

<style>
  img {
    flex: none;
  }
</style>

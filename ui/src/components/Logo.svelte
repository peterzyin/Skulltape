<script lang="ts">
  import large from '../assets/logo.svg';
  import small from '../assets/logo-small.svg';

  let { size = 16 }: { size?: number } = $props();
</script>

<!-- The name always stands beside it, or in the taskbar. -->
<img src={size > 48 ? large : small} alt="" width={size} height={size} draggable="false" data-tauri-drag-region />

<style>
  img {
    flex: none;
  }
</style>

<script lang="ts">
  // An icon of CS2 in the colour of the text.
  let { url, height }: { url: string | undefined; height: number } = $props();
</script>

{#if url}
  <!-- The hidden picture gives the box its width, the mask gives it the shape. -->
  <span style:mask-image="url('{url}')"><img src={url} {height} alt="" draggable="false" /></span>
{/if}

<style>
  span {
    display: inline-block;
    flex: none;
    background: currentColor;
    mask: center / contain no-repeat;
    vertical-align: -2px;
  }

  img {
    display: block;
    width: auto;
    visibility: hidden;
  }
</style>

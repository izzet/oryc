<script lang="ts">
  let {
    x,
    y,
    moveId,
    onadd,
    onmove,
  }: {
    x: number;
    y: number;
    /** The comment that can be pointed at this selection, if one is picked. */
    moveId?: string;
    onadd: () => void;
    onmove: () => void;
  } = $props();
  let width = $state(0);
</script>

<div
  class="comment-selection-actions"
  role="toolbar"
  tabindex="-1"
  aria-label="Selection actions"
  bind:clientWidth={width}
  style:left={`max(8px, min(${x}px, calc(100% - ${width + 8}px)))`}
  style:top={`${y}px`}
  onpointerdown={(event) => event.stopPropagation()}
>
  {#if moveId}
    <button
      type="button"
      class="comment-selection-pill comment-selection-move"
      onclick={onmove}>Move {moveId} here</button
    >
  {/if}
  <button type="button" class="comment-selection-pill" onclick={onadd}
    >Add comment</button
  >
</div>

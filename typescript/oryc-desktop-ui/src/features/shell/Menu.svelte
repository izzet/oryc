<script lang="ts">
  import type { Snippet } from 'svelte';

  // The one dropdown used across the toolbar. Its items are plain buttons:
  // aria-pressed marks a choice, data-key shows a shortcut.
  let {
    trigger,
    triggerClass = '',
    label,
    title,
    children,
  }: {
    trigger: Snippet;
    triggerClass?: string;
    label?: string;
    title?: string;
    children: Snippet;
  } = $props();

  const id = $props.id();
  let button = $state<HTMLButtonElement>();
  let list = $state<HTMLDivElement>();

  // The popover sits in the top layer, so it is placed under its button by
  // hand, opening away from the nearer window edge.
  function place(event: ToggleEvent) {
    if (event.newState !== 'open' || !button || !list) return;
    const bounds = button.getBoundingClientRect();
    const fromRight = bounds.left > window.innerWidth / 2;
    list.style.left = fromRight ? 'auto' : `${bounds.left}px`;
    list.style.right = fromRight
      ? `${window.innerWidth - bounds.right}px`
      : 'auto';
    list.style.top = `${bounds.bottom + 4}px`;
  }
  function chosen(event: MouseEvent) {
    if (!(event.target as Element).closest('button')) return;
    if (list?.matches(':popover-open')) list.hidePopover();
  }
</script>

<div class="menu">
  <button
    type="button"
    class="menu-trigger {triggerClass}"
    popovertarget={id}
    aria-label={label}
    {title}
    bind:this={button}>{@render trigger()}</button
  >
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    {id}
    class="menu-list"
    popover="auto"
    bind:this={list}
    onbeforetoggle={place}
    onclick={chosen}
  >
    {@render children()}
  </div>
</div>

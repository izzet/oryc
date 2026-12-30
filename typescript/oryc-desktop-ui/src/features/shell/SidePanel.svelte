<script lang="ts">
  import { untrack, type Snippet } from 'svelte';

  // Every side panel is this component, so both sides behave the same. Its
  // default width and limits are the --panel-* values in app.css.
  let {
    name,
    side,
    label,
    title,
    heading,
    closeLabel,
    onclose,
    children,
  }: {
    /** Names the panel's class and its remembered width. */
    name: string;
    side: 'left' | 'right';
    label: string;
    title?: string;
    /** Replaces the title, for a panel with its own header controls. */
    heading?: Snippet;
    closeLabel: string;
    onclose: () => void;
    children: Snippet;
  } = $props();

  const STEP = 16;
  const key = untrack(() => `oryc.panel-width.${name}`);
  let panel = $state<HTMLElement>();
  let width = $state<number | null>(Number(localStorage.getItem(key)) || null);
  let shown = $state(0);
  let drag: { x: number; width: number } | null = null;

  const length = (property: string) =>
    parseFloat(getComputedStyle(panel!).getPropertyValue(property));

  // A panel stops at its own limits, and earlier if the document would get
  // narrower than --document-min.
  function resize(next: number) {
    const row = panel!.parentElement!;
    let others = 0;
    for (const other of row.querySelectorAll<HTMLElement>(
      ':scope > .side-panel',
    ))
      if (other !== panel) others += other.offsetWidth;
    const min = length('--panel-min');
    const room = row.clientWidth - others - length('--document-min');
    const max = Math.max(min, Math.min(length('--panel-max'), room));
    width = Math.round(Math.min(max, Math.max(min, next)));
  }
  function remember() {
    if (width !== null) localStorage.setItem(key, String(width));
  }
  function reset() {
    width = null;
    localStorage.removeItem(key);
  }
  function start(event: PointerEvent) {
    if (event.button !== 0) return;
    event.preventDefault();
    drag = { x: event.clientX, width: panel!.offsetWidth };
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }
  function move(event: PointerEvent) {
    if (!drag) return;
    const delta = event.clientX - drag.x;
    resize(drag.width + (side === 'left' ? delta : -delta));
  }
  function end() {
    if (!drag) return;
    drag = null;
    remember();
  }
  function keyboard(event: KeyboardEvent) {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    event.stopPropagation();
    const grows = event.key === (side === 'left' ? 'ArrowRight' : 'ArrowLeft');
    resize(panel!.offsetWidth + (grows ? STEP : -STEP));
    remember();
  }

  $effect(() => {
    const element = panel!;
    const observer = new ResizeObserver(() => (shown = element.offsetWidth));
    observer.observe(element);
    return () => observer.disconnect();
  });
</script>

<aside
  class="side-panel {side} {name}"
  aria-label={label}
  style:--panel-width={width === null ? undefined : `${width}px`}
  bind:this={panel}
>
  <div class="panel-header">
    {#if heading}{@render heading()}{:else}<h3>{title}</h3>{/if}
    <button
      type="button"
      class="comment-icon-btn"
      onclick={onclose}
      aria-label={closeLabel}>×</button
    >
  </div>
  {@render children()}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="panel-resize"
    role="separator"
    aria-orientation="vertical"
    aria-label={`Resize ${label.toLowerCase()}`}
    aria-valuenow={shown}
    tabindex="0"
    title="Drag to resize, double-click to reset"
    onpointerdown={start}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
    onlostpointercapture={end}
    ondblclick={reset}
    onkeydown={keyboard}
  ></div>
</aside>

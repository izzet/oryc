<script lang="ts">
  import { onMount } from 'svelte';
  import { fullscreenShortcut } from '../../lib/platform';

  let {
    src,
    alt,
    label,
    diagram = false,
    fullscreen = false,
    onfullscreen,
    onclose,
  }: {
    src: string;
    alt: string;
    label: string;
    diagram?: boolean;
    fullscreen?: boolean;
    onfullscreen: (value: boolean) => Promise<void>;
    onclose: () => void;
  } = $props();

  const minScale = 0.1;
  const maxScale = 8;
  const fitPadding = 48;

  let dialog = $state<HTMLDivElement>();
  let stage = $state<HTMLDivElement>();
  let imageEl = $state<HTMLImageElement>();
  let stageSize = $state({ width: 0, height: 0 });
  let natural = $state({ width: 0, height: 0 });
  let mode = $state<'fit' | 'actual' | 'custom'>('fit');
  let customScale = $state(1);
  let pan = $state({ x: 0, y: 0 });
  let dragging = $state(false);
  let drag:
    | { id: number; startX: number; startY: number; panX: number; panY: number }
    | undefined;
  let moved = false;

  const clamp = (value: number, min: number, max: number) =>
    Math.min(max, Math.max(min, value));

  let fitScale = $derived.by(() => {
    if (
      !natural.width ||
      !natural.height ||
      !stageSize.width ||
      !stageSize.height
    )
      return 1;
    const availableWidth = Math.max(64, stageSize.width - fitPadding);
    const availableHeight = Math.max(64, stageSize.height - fitPadding);
    return clamp(
      Math.min(
        availableWidth / natural.width,
        availableHeight / natural.height,
      ),
      minScale,
      4,
    );
  });

  let scale = $derived(
    mode === 'fit' ? fitScale : mode === 'actual' ? 1 : customScale,
  );

  let renderedWidth = $derived(natural.width ? natural.width * scale : 0);
  let renderedHeight = $derived(natural.height ? natural.height * scale : 0);
  let canPan = $derived(
    renderedWidth > stageSize.width + 1 ||
      renderedHeight > stageSize.height + 1,
  );

  function clampPan(x: number, y: number, targetScale = scale) {
    if (
      !natural.width ||
      !natural.height ||
      !stageSize.width ||
      !stageSize.height
    )
      return { x: 0, y: 0 };
    const overflowX = Math.max(
      0,
      (natural.width * targetScale - stageSize.width) / 2,
    );
    const overflowY = Math.max(
      0,
      (natural.height * targetScale - stageSize.height) / 2,
    );
    return {
      x: overflowX > 0 ? clamp(x, -overflowX, overflowX) : 0,
      y: overflowY > 0 ? clamp(y, -overflowY, overflowY) : 0,
    };
  }

  $effect(() => {
    const clamped = clampPan(pan.x, pan.y, scale);
    if (clamped.x !== pan.x || clamped.y !== pan.y) pan = clamped;
  });

  function updateNaturalSize() {
    if (!imageEl) return;
    const width = imageEl.naturalWidth;
    const height = imageEl.naturalHeight;
    if (width > 0 && height > 0) natural = { width, height };
  }

  $effect(() => {
    void src;
    if (imageEl?.complete && imageEl.naturalWidth > 0) updateNaturalSize();
  });

  function setFit() {
    mode = 'fit';
    pan = { x: 0, y: 0 };
  }

  function setActual() {
    mode = 'actual';
    pan = { x: 0, y: 0 };
  }

  function zoomBy(factor: number, clientX?: number, clientY?: number) {
    const next = clamp(scale * factor, minScale, maxScale);
    if (
      clientX !== undefined &&
      clientY !== undefined &&
      stage &&
      natural.width > 0 &&
      natural.height > 0
    ) {
      const bounds = stage.getBoundingClientRect();
      const offsetX = clientX - (bounds.left + bounds.width / 2);
      const offsetY = clientY - (bounds.top + bounds.height / 2);
      const ratio = next / scale;
      pan = clampPan(
        offsetX - (offsetX - pan.x) * ratio,
        offsetY - (offsetY - pan.y) * ratio,
        next,
      );
    } else {
      pan = clampPan(pan.x, pan.y, next);
    }
    mode = 'custom';
    customScale = next;
  }

  function toggleDoubleClickZoom(event: MouseEvent) {
    if (mode === 'fit') {
      if (Math.abs(fitScale - 1) < 0.08) {
        zoomBy(2, event.clientX, event.clientY);
      } else {
        setActual();
      }
    } else {
      setFit();
    }
  }

  let wheelFrame: number | undefined;
  let pendingWheel:
    { factor: number; clientX: number; clientY: number } | undefined;
  let panFrame: number | undefined;
  let pendingPan: { x: number; y: number } | undefined;

  function handleWheel(event: WheelEvent) {
    event.preventDefault();
    const factor = event.deltaY < 0 ? 1.2 : 1 / 1.2;
    if (pendingWheel) {
      pendingWheel.factor *= factor;
      pendingWheel.clientX = event.clientX;
      pendingWheel.clientY = event.clientY;
    } else {
      pendingWheel = {
        factor,
        clientX: event.clientX,
        clientY: event.clientY,
      };
    }
    if (wheelFrame !== undefined) return;
    wheelFrame = requestAnimationFrame(() => {
      wheelFrame = undefined;
      const queued = pendingWheel;
      pendingWheel = undefined;
      if (!queued) return;
      zoomBy(queued.factor, queued.clientX, queued.clientY);
    });
  }

  function pointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    if (!(event.target instanceof Element)) return;
    if (!event.target.closest('.markdown-lightbox-frame')) return;
    if (!canPan) return;
    event.preventDefault();
    drag = {
      id: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      panX: pan.x,
      panY: pan.y,
    };
    moved = false;
    dragging = true;
    stage?.setPointerCapture(event.pointerId);
  }

  function pointerMove(event: PointerEvent) {
    if (!drag || drag.id !== event.pointerId) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if (Math.abs(dx) > 2 || Math.abs(dy) > 2) moved = true;
    pendingPan = clampPan(drag.panX + dx, drag.panY + dy);
    if (panFrame !== undefined) return;
    panFrame = requestAnimationFrame(() => {
      panFrame = undefined;
      if (pendingPan) {
        pan = pendingPan;
        pendingPan = undefined;
      }
    });
  }

  function pointerUp(event: PointerEvent) {
    if (!drag || drag.id !== event.pointerId) return;
    if (panFrame !== undefined) {
      cancelAnimationFrame(panFrame);
      panFrame = undefined;
    }
    if (pendingPan) {
      pan = pendingPan;
      pendingPan = undefined;
    }
    if (stage?.hasPointerCapture(event.pointerId))
      stage.releasePointerCapture(event.pointerId);
    drag = undefined;
    dragging = false;
  }

  function stageClick(event: MouseEvent) {
    if (moved) {
      moved = false;
      return;
    }
    if (event.target === stage) close();
  }

  function close() {
    if (fullscreen) void onfullscreen(false);
    onclose();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    if (
      event.key === 'F11' ||
      (event.ctrlKey && event.metaKey && event.key.toLowerCase() === 'f')
    ) {
      event.preventDefault();
      event.stopPropagation();
      void onfullscreen(!fullscreen);
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === '+' || event.key === '=') {
      event.preventDefault();
      zoomBy(1.25);
    } else if (event.key === '-') {
      event.preventDefault();
      zoomBy(1 / 1.25);
    } else if (event.key === '0') {
      event.preventDefault();
      setFit();
    } else if (event.key === '1') {
      event.preventDefault();
      setActual();
    }
  }

  onMount(() => {
    dialog?.focus();
    updateNaturalSize();
    const measure = () => {
      if (!stage) return;
      const rect = stage.getBoundingClientRect();
      if (stageSize.width === rect.width && stageSize.height === rect.height)
        return;
      stageSize = { width: rect.width, height: rect.height };
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (stage) observer.observe(stage);
    window.addEventListener('resize', measure);
    stage?.addEventListener('wheel', handleWheel, { passive: false });
    return () => {
      if (wheelFrame !== undefined) cancelAnimationFrame(wheelFrame);
      if (panFrame !== undefined) cancelAnimationFrame(panFrame);
      observer.disconnect();
      window.removeEventListener('resize', measure);
      stage?.removeEventListener('wheel', handleWheel);
    };
  });
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="markdown-lightbox"
  class:fullscreen
  role="dialog"
  aria-modal="true"
  aria-label={alt || label || 'Expanded image'}
  tabindex="-1"
  bind:this={dialog}
>
  <header class="markdown-lightbox-bar">
    <div class="markdown-lightbox-meta">
      <strong title={alt || label}>{alt || label || 'Image'}</strong>
      {#if label && label !== alt}
        <span class="muted small" title={label}>{label}</span>
      {/if}
      {#if natural.width > 0 && natural.height > 0}
        <span class="muted small">{natural.width} × {natural.height} px</span>
      {/if}
    </div>
    <div class="markdown-lightbox-actions">
      <button
        type="button"
        aria-label="Zoom out"
        title="Zoom out (-)"
        onclick={() => zoomBy(1 / 1.25)}>−</button
      >
      <span class="markdown-lightbox-zoom" aria-label="Zoom level"
        >{Math.round(scale * 100)}%</span
      >
      <button
        type="button"
        aria-label="Zoom in"
        title="Zoom in (+)"
        onclick={() => zoomBy(1.25)}>+</button
      >
      <button
        type="button"
        class:pressed={mode === 'fit'}
        aria-pressed={mode === 'fit'}
        title="Fit image (0)"
        onclick={setFit}>Fit</button
      >
      <button
        type="button"
        class:pressed={mode === 'actual'}
        aria-pressed={mode === 'actual'}
        title="Actual size (1)"
        onclick={setActual}>1:1</button
      >
      <button
        type="button"
        class:pressed={fullscreen}
        aria-pressed={fullscreen}
        title={`Toggle fullscreen (${fullscreenShortcut})`}
        onclick={() => void onfullscreen(!fullscreen)}>Fullscreen</button
      >
      <button
        type="button"
        aria-label="Close expanded image"
        title="Close (Esc)"
        onclick={close}>×</button
      >
    </div>
  </header>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="markdown-lightbox-stage"
    class:pannable={canPan}
    class:dragging
    bind:this={stage}
    onclick={stageClick}
    onpointerdown={pointerDown}
    onpointermove={pointerMove}
    onpointerup={pointerUp}
    onpointercancel={pointerUp}
    onlostpointercapture={pointerUp}
  >
    <div
      class="markdown-lightbox-frame"
      class:diagram
      style:transform={diagram
        ? `translate(${pan.x}px, ${pan.y}px)`
        : `translate(${pan.x}px, ${pan.y}px) scale(${scale})`}
      ondblclick={toggleDoubleClickZoom}
    >
      <img
        bind:this={imageEl}
        {src}
        {alt}
        draggable="false"
        style:width={diagram
          ? renderedWidth
            ? `${renderedWidth}px`
            : undefined
          : natural.width
            ? `${natural.width}px`
            : undefined}
        style:height={diagram
          ? renderedHeight
            ? `${renderedHeight}px`
            : undefined
          : natural.height
            ? `${natural.height}px`
            : undefined}
        onload={updateNaturalSize}
      />
    </div>
  </div>
</div>

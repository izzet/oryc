<script lang="ts">
  import AppMenu from '../shell/AppMenu.svelte';
  import Menu from '../shell/Menu.svelte';
  import FooterToggle from '../shell/FooterToggle.svelte';
  import { useFooter } from '../shell/footer.svelte';
  import type { Snippet } from 'svelte';
  import { onMount, onDestroy, tick, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    altShortcut,
    fullscreenShortcut,
    modBadge,
    modShortcut,
  } from '../../lib/platform';
  import type {
    CommentAnchor,
    Comment,
    DocumentInfo,
    ImageView,
    ImageZoomMode,
  } from '../../lib/types';
  import { commentAnchorSummary, type CommentDraft } from '../../lib/comments';
  import {
    pictureToPngBlob,
    colorText,
    decodeImage,
    PixelSampler,
    type Picture,
    type Pixel,
  } from '../../lib/image/pixels';
  import {
    frameRectangle,
    initialView,
    initialViewFor,
    panBy,
    rectangleBetween,
    sourcePixel,
    transformFor,
    zoomAround,
    type Point,
    type Rectangle,
    type Size,
  } from '../../lib/image/viewport';
  import { MermaidError } from '../../lib/image/mermaid';
  import ImageInspector from './ImageInspector.svelte';
  import SelectionActions from '../document/SelectionActions.svelte';

  let {
    doc,
    fullscreen,
    commentsOpen = false,
    commentsPanel,
    selectedCommentId = null,
    ontogglecomments = () => {},
    onstartcomment = () => {},
    onselectcomment = () => {},
    movableId,
    onmovecomment = () => {},
    onfullscreen,
    onerror,
    onbusy,
  }: {
    doc: DocumentInfo;
    fullscreen: boolean;
    commentsOpen?: boolean;
    commentsPanel?: Snippet;
    selectedCommentId?: string | null;
    ontogglecomments?: () => void;
    onstartcomment?: (draft: CommentDraft) => void;
    onselectcomment?: (commentId: string) => void;
    movableId?: string;
    onmovecomment?: (anchor: CommentAnchor) => void;
    onfullscreen: (value: boolean) => Promise<void>;
    onerror: (id: string, message: string, line?: number) => void;
    onbusy: (id: string, busy: boolean) => void;
  } = $props();

  let surface = $state<HTMLDivElement>()!;
  let canvas = $state<HTMLCanvasElement>()!;
  let picture = $state.raw<Picture>();
  let viewport = $state<Size>({ width: 0, height: 0 });
  let dpr = $state(1);
  const initial = untrack(() => ({ id: doc.id, view: doc.view }));
  let view = $state<ImageView | undefined>(initial.view.image ?? undefined);
  let hover = $state<Pixel>();
  let samples = $state<Pixel[]>([]);
  let selection = $state<Rectangle>();
  let inspector = $state(false);
  let colorFormat = $state<'hex' | 'rgb'>('hex');
  // Off until asked for, and then remembered.
  const crosshairKey = 'oryc.crosshair';
  let crosshair = $state(localStorage.getItem(crosshairKey) === 'on');
  function toggleCrosshair() {
    crosshair = !crosshair;
    localStorage.setItem(crosshairKey, crosshair ? 'on' : 'off');
  }
  let space = $state(false);
  let panning = $state(false);
  let copied = $state(false);
  let imageBytes = $state(0);
  let displayedSnapshot = $state('');
  let failure = $state('');
  let noun = $derived(doc.format === 'mermaid' ? 'diagram' : 'image');
  let savingCopy = $state(false);
  let printing = $state(false);
  let printUrl = $state<string>();
  let printImg = $state<HTMLImageElement>();
  let afterPrintListener: (() => void) | undefined;
  let sampler: PixelSampler;
  let active = true;
  let requested = '';
  let generation = 0;
  let saveTimer: ReturnType<typeof setTimeout>;
  let copyTimer: ReturnType<typeof setTimeout>;
  let dirty = false;
  let navigated = '';
  let pendingSample: Point | undefined;
  let sampleFrame: number | undefined;
  let gesture:
    | {
        id: number;
        mode: 'pan' | 'select';
        start: Point;
        last: Point;
        pixel?: Point;
      }
    | undefined;
  let dragged = false;
  let menu = $state<Point>();
  let menuEl = $state<HTMLDivElement>();
  let transform = $derived(
    picture && view && viewport.width && viewport.height
      ? transformFor(picture, viewport, view, dpr)
      : undefined,
  );
  let annotationRect = $derived(
    doc.annotation?.anchor.kind === 'image'
      ? doc.annotation.anchor.rect
      : undefined,
  );
  let openCommentsCount = $derived(
    doc.comments.filter((comment) => comment.status === 'open').length,
  );
  let imageComments = $derived(
    doc.comments.filter(
      (
        comment,
      ): comment is Comment & {
        anchor: { kind: 'image'; rect: Rectangle };
      } =>
        comment.anchor.kind === 'image' &&
        (comment.status === 'open' || comment.id === selectedCommentId),
    ),
  );
  function startSelectionComment(region: Rectangle) {
    const anchor = { kind: 'image' as const, rect: region };
    onstartcomment({
      anchor,
      summary: commentAnchorSummary(anchor),
    });
    selection = undefined;
    menu = undefined;
  }
  function moveToRegion(region: Rectangle) {
    onmovecomment({ kind: 'image', rect: region });
    selection = undefined;
    menu = undefined;
  }
  let cursorPosition = $derived(
    hover && transform
      ? {
          x: transform.x + (hover.x + 0.5) * transform.scale,
          y: transform.y + (hover.y + 0.5) * transform.scale,
        }
      : undefined,
  );
  const modes: [ImageZoomMode, string][] = [
    ['fit_width', 'Fit width'],
    ['fit_image', 'Fit image'],
    ['fill', 'Fill'],
    ['actual', '1:1'],
  ];
  const selectionText = (rect: Rectangle) =>
    `${rect.x}, ${rect.y} · ${rect.width} × ${rect.height} px`;

  async function load(t: DocumentInfo) {
    if (
      !t.snapshot ||
      t.snapshot === requested ||
      t.snapshot === displayedSnapshot ||
      t.format === 'pdf' ||
      t.format === 'markdown'
    )
      return;
    const snapshot = (requested = t.snapshot);
    const sequence = ++generation;
    const isCurrent = () => active && sequence === generation;
    const args = { id: t.id, snapshot };
    let leased = false;
    let candidate: Picture | undefined;
    onerror(t.id, '');
    failure = '';
    onbusy(t.id, true);
    try {
      const bytes = await invoke<ArrayBuffer>('snapshot', args);
      leased = true;
      if (!isCurrent()) return;
      candidate = await decodeImage(bytes, t.format);
      if (!isCurrent()) return;
      const size = { width: candidate.width, height: candidate.height };
      if (
        candidate.width !== picture?.width ||
        candidate.height !== picture?.height
      )
        selection = undefined;
      picture?.close();
      clearPrint();
      picture = candidate;
      candidate = undefined;
      hover = undefined;
      imageBytes = bytes.byteLength;
      displayedSnapshot = snapshot;
      await tick();
      if (!isCurrent()) return;
      measureViewport();
      await tick();
      if (!isCurrent()) return;
      await invoke('acknowledge', {
        ...args,
        generation: t.generation,
        success: true,
        rendered: { kind: 'image', size },
      });
      leased = false;
    } catch (error) {
      if (isCurrent()) {
        if (leased) {
          await invoke('acknowledge', {
            ...args,
            generation: t.generation,
            success: false,
          }).catch(() => {});
          leased = false;
        }
        if (isCurrent()) {
          failure = error instanceof Error ? error.message : String(error);
          if (error instanceof MermaidError) onerror(t.id, failure, error.line);
          else onerror(t.id, `Could not display ${t.name}: ${failure}`);
        }
      }
    } finally {
      candidate?.close();
      if (leased) await invoke('release_snapshot', args).catch(() => {});
      if (isCurrent()) onbusy(t.id, false);
    }
  }

  $effect(() => {
    // Read the individual snapshot field so status and view updates do not decode again.
    const snapshot = doc.snapshot;
    if (snapshot) untrack(() => void load(doc));
  });

  $effect.pre(() => {
    if (!view && picture && viewport.width > 0 && viewport.height > 0)
      view = initialViewFor(picture, viewport, dpr);
  });
  $effect(() => {
    const navigation = doc.navigation;
    if (
      navigation?.anchor.kind !== 'image' ||
      navigation.token === navigated ||
      !picture ||
      !transform ||
      displayedSnapshot !== doc.confirmed
    )
      return;
    navigated = navigation.token;
    moveView(
      frameRectangle(picture, viewport, transform, navigation.anchor.rect, dpr),
    );
  });

  $effect(() => {
    const ctx = canvas?.getContext('2d');
    if (!ctx) return;
    const { width, height } = viewport;
    const physicalWidth = Math.max(1, Math.round(width * dpr));
    const physicalHeight = Math.max(1, Math.round(height * dpr));
    if (canvas.width !== physicalWidth || canvas.height !== physicalHeight) {
      canvas.width = physicalWidth;
      canvas.height = physicalHeight;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    if (picture && transform) {
      ctx.imageSmoothingEnabled = transform.scale * dpr < 1;
      ctx.drawImage(
        picture.source,
        transform.x,
        transform.y,
        picture.width * transform.scale,
        picture.height * transform.scale,
      );
    }
  });

  function measureViewport() {
    if (!surface) return;
    const { width, height } = surface.getBoundingClientRect();
    const nextDpr = window.devicePixelRatio;
    if (
      viewport.width === width &&
      viewport.height === height &&
      dpr === nextDpr
    ) {
      return;
    }
    viewport = { width, height };
    dpr = nextDpr;
  }

  onMount(() => {
    sampler = new PixelSampler();
    const observer = new ResizeObserver(measureViewport);
    observer.observe(surface);
    window.addEventListener('resize', measureViewport);
    surface.addEventListener('wheel', wheel, { passive: false });
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measureViewport);
      surface.removeEventListener('wheel', wheel);
    };
  });

  onDestroy(() => {
    active = false;
    clearPrint();
    clearTimeout(saveTimer);
    clearTimeout(copyTimer);
    if (sampleFrame !== undefined) cancelAnimationFrame(sampleFrame);
    if (wheelFrame !== undefined) cancelAnimationFrame(wheelFrame);
    void save();
    picture?.close();
  });

  function clearPrint() {
    if (afterPrintListener) {
      window.removeEventListener('afterprint', afterPrintListener);
      afterPrintListener = undefined;
    }
    if (printUrl) {
      URL.revokeObjectURL(printUrl);
      printUrl = undefined;
    }
  }

  async function printImage() {
    if (!picture || printing) return;
    clearPrint();
    printing = true;
    const current = picture;
    try {
      let url: string;
      if (current.source instanceof HTMLImageElement) url = current.source.src;
      else {
        const blob = await pictureToPngBlob(current);
        if (!active || picture !== current) return;
        url = URL.createObjectURL(blob);
      }
      printUrl = url;
      await tick();
      if (!active || printUrl !== url) {
        URL.revokeObjectURL(url);
        return;
      }
      if (printImg) {
        if (!printImg.complete) {
          await Promise.race([
            new Promise<void>((resolve) => {
              printImg!.addEventListener('load', () => resolve(), {
                once: true,
              });
              printImg!.addEventListener('error', () => resolve(), {
                once: true,
              });
            }),
            new Promise<void>((resolve) => setTimeout(resolve, 1000)),
          ]);
        }
        if (printImg.decode) {
          // WebKit can defer img.decode() indefinitely inside display:none print containers.
          await Promise.race([
            printImg.decode().catch(() => {}),
            new Promise<void>((resolve) => setTimeout(resolve, 100)),
          ]);
        }
      }
      await new Promise<void>((resolve) =>
        requestAnimationFrame(() => resolve()),
      );
      if (!active || printUrl !== url) return;
      const cleanup = () => {
        if (printUrl === url) clearPrint();
      };
      afterPrintListener = cleanup;
      window.addEventListener('afterprint', cleanup, { once: true });
      printing = false;
      window.print();
    } catch (error) {
      clearPrint();
      onerror(doc.id, `Could not prepare image for printing: ${String(error)}`);
    } finally {
      printing = false;
    }
  }

  export async function save() {
    if (!dirty || !view) return;
    dirty = false;
    await invoke('update_view', {
      id: initial.id,
      view: { ...initial.view, image: { ...view } },
    }).catch(() => {});
  }

  function point(event: MouseEvent): Point {
    const bounds = surface.getBoundingClientRect();
    return { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
  }

  function moveView(next: ImageView) {
    view = next;
    hover = undefined;
    dirty = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void save(), 350);
  }

  function zoom(
    factor: number,
    at: Point = { x: viewport.width / 2, y: viewport.height / 2 },
  ) {
    if (picture && transform)
      moveView(zoomAround(picture, viewport, transform, at, factor, dpr));
  }

  function pan(movement: Point) {
    if (picture && transform && view)
      moveView(panBy(picture, viewport, view, transform, movement));
  }

  function pixelAt(at: Point, bound = false) {
    return picture && transform
      ? sourcePixel(picture, transform, at, bound)
      : undefined;
  }

  function queueSample(at: Point | undefined) {
    pendingSample = at;
    if (sampleFrame !== undefined) return;
    sampleFrame = requestAnimationFrame(() => {
      sampleFrame = undefined;
      const pixel = pendingSample && pixelAt(pendingSample);
      if (picture && pixel && sampler) {
        if (hover?.x !== pixel.x || hover.y !== pixel.y)
          hover = sampler.sample(picture, pixel);
      } else {
        hover = undefined;
      }
    });
  }

  let wheelFrame: number | undefined;
  let pendingWheel:
    { zoomFactor: number; panX: number; panY: number; at: Point } | undefined;

  function wheel(event: WheelEvent) {
    if (!transform || gesture) return;
    event.preventDefault();
    const unit =
      event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? viewport.height : 1;
    const at = point(event);
    const next = pendingWheel ?? { zoomFactor: 1, panX: 0, panY: 0, at };
    next.at = at;
    if (event.ctrlKey || event.metaKey) {
      next.zoomFactor *= Math.exp((-event.deltaY * unit) / 480);
    } else if (event.shiftKey && !event.deltaX) {
      next.panX += -event.deltaY * unit;
    } else {
      next.panX += -event.deltaX * unit;
      next.panY += -event.deltaY * unit;
    }
    pendingWheel = next;
    if (wheelFrame !== undefined) return;
    wheelFrame = requestAnimationFrame(() => {
      wheelFrame = undefined;
      const queued = pendingWheel;
      pendingWheel = undefined;
      if (!queued || !active) return;
      if (queued.zoomFactor !== 1) zoom(queued.zoomFactor, queued.at);
      if (queued.panX || queued.panY) pan({ x: queued.panX, y: queued.panY });
      queueSample(queued.at);
    });
  }

  function pointerDown(event: PointerEvent) {
    if (
      gesture ||
      (event.target instanceof Element &&
        event.target.closest('.image-context-menu'))
    )
      return;
    menu = undefined;
    dragged = false;
    const at = point(event);
    const pixel = pixelAt(at);
    const grab = event.button === 1 || (event.button === 0 && space);
    if (grab || (event.button === 2 && pixel)) {
      event.preventDefault();
      surface.focus();
      surface.setPointerCapture(event.pointerId);
      gesture = {
        id: event.pointerId,
        mode: grab ? 'pan' : 'select',
        start: at,
        last: at,
        pixel,
      };
      panning = grab;
    } else if (event.button === 0 && picture && pixel && sampler) {
      surface.focus();
      hover = sampler.sample(picture, pixel);
      samples = [hover, ...samples].slice(0, 50);
    }
  }

  function pointerMove(event: PointerEvent) {
    if (
      menu &&
      event.target instanceof Element &&
      event.target.closest('.image-context-menu')
    )
      return;
    const at = point(event);
    if (gesture?.id === event.pointerId) {
      if (gesture.mode === 'pan') {
        pan({ x: at.x - gesture.last.x, y: at.y - gesture.last.y });
      } else if (
        gesture.pixel &&
        (dragged ||
          Math.hypot(at.x - gesture.start.x, at.y - gesture.start.y) >= 3)
      ) {
        dragged = true;
        const end = pixelAt(at, true);
        if (end) selection = rectangleBetween(gesture.pixel, end);
      }
      gesture.last = at;
    }
    if (gesture?.mode !== 'pan') {
      queueSample(at);
    }
  }

  function pointerEnd(event: PointerEvent) {
    if (gesture?.id !== event.pointerId) return;
    if (event.type === 'pointerup') pointerMove(event);
    if (surface.hasPointerCapture(event.pointerId))
      surface.releasePointerCapture(event.pointerId);
    gesture = undefined;
    panning = false;
  }

  async function contextMenu(event: MouseEvent) {
    event.preventDefault();
    if (dragged || !picture) return;
    const at = point(event);
    queueSample(at);
    menu = {
      x: Math.max(0, Math.min(viewport.width - 208, at.x)),
      y: Math.max(0, Math.min(viewport.height - (selection ? 184 : 84), at.y)),
    };
    await tick();
    if (menu && menuEl) {
      const bounds = menuEl.getBoundingClientRect();
      menu = {
        x: Math.max(0, Math.min(viewport.width - bounds.width - 4, at.x)),
        y: Math.max(0, Math.min(viewport.height - bounds.height - 4, at.y)),
      };
    }
  }

  function blur() {
    space = false;
    gesture = undefined;
    panning = false;
    menu = undefined;
  }

  export function print() {
    if (picture) void printImage();
  }

  function keyboard(event: KeyboardEvent) {
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'p'
    ) {
      event.preventDefault();
      if (picture) void printImage();
      return;
    }
    if (
      event.key === 'F11' ||
      (event.ctrlKey && event.metaKey && event.key.toLowerCase() === 'f')
    ) {
      event.preventDefault();
      void onfullscreen(!fullscreen);
      return;
    }
    if (event.key === 'Escape') {
      if (menu) menu = undefined;
      else if (selection) selection = undefined;
      else if (doc.annotation) void dismissAnnotation(doc.annotation.token);
      else if (fullscreen) void onfullscreen(false);
      return;
    }
    if (
      event.target instanceof HTMLElement &&
      event.target.closest('button, input, select, textarea, [contenteditable]')
    )
      return;
    if (event.code === 'Space' && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      space = true;
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      ['+', '=', '-'].includes(event.key)
    ) {
      event.preventDefault();
      zoom(event.key === '-' ? 1 / 1.15 : 1.15);
    }
  }

  async function dismissAnnotation(token: string) {
    try {
      await invoke('dismiss_annotation', { id: doc.id, token });
    } catch (error) {
      onerror(doc.id, String(error));
    }
  }

  function showCopied() {
    copied = true;
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copied = false;
    }, 1400);
  }

  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      showCopied();
    } catch (error) {
      onerror(doc.id, `Could not copy to the clipboard: ${String(error)}`);
    }
  }

  async function copyImage(region?: Rectangle) {
    if (!picture) return;
    try {
      const blob = await pictureToPngBlob(picture, region);
      await navigator.clipboard.write([
        new ClipboardItem({ 'image/png': blob }),
      ]);
      showCopied();
    } catch (error) {
      onerror(
        doc.id,
        `Could not copy image to the clipboard: ${String(error)}`,
      );
    }
  }

  async function saveCopy() {
    if (!displayedSnapshot || savingCopy) return;
    savingCopy = true;
    try {
      await invoke('save_to_local', {
        id: doc.id,
        snapshot: displayedSnapshot,
        name: doc.name,
      });
    } catch (error) {
      onerror(doc.id, `Could not save a copy: ${String(error)}`);
    } finally {
      savingCopy = false;
    }
  }
  useFooter(footer);
</script>

{#snippet readout()}
  {#if picture}
    <div class="image-readout" aria-label="Image coordinates">
      <span>{picture.width} × {picture.height} px</span>
      {#if hover}<span>{hover.x}, {hover.y}</span><span
          class="image-readout-color"
        >
          <span class="image-swatch" style:background={colorText(hover, 'rgb')}
          ></span>{colorText(hover, colorFormat)}
        </span>{/if}
      {#if selection}<span>Selection {selectionText(selection)}</span>{/if}
      {#if copied}<span role="status">Copied</span>{/if}
    </div>
  {/if}
{/snippet}

{#snippet footer()}
  {#if picture}
    {@render readout()}
    <span class="separator"></span>
  {/if}
  <FooterToggle
    icon="crosshair"
    label="Crosshair"
    pressed={crosshair}
    onclick={toggleCrosshair}
  />
{/snippet}

<svelte:window
  onkeydown={keyboard}
  onkeyup={(event) => {
    if (event.code === 'Space') space = false;
  }}
  onblur={blur}
/>

<section class="image-viewer" class:fullscreen>
  {#if !fullscreen}
    <div class="toolbar image-toolbar" aria-label="Image tools">
      <AppMenu />
      <div class="separator"></div>
      <button
        onclick={() => zoom(1 / 1.15)}
        disabled={!picture}
        aria-label="Zoom out">−</button
      >
      <Menu triggerClass="image-zoom" title="Zoom options">
        {#snippet trigger()}{transform
            ? `${Math.round(transform.scale * dpr * 100)}%`
            : '—'}{/snippet}
        {#each modes as [mode, label] (mode)}
          <button
            type="button"
            aria-pressed={view?.mode === mode}
            disabled={!picture}
            onclick={() => moveView(initialView(mode))}>{label}</button
          >
        {/each}
      </Menu>
      <button
        onclick={() => zoom(1.15)}
        disabled={!picture}
        aria-label="Zoom in">+</button
      >
      <div class="toolbar-spacer"></div>
      <Menu>
        {#snippet trigger()}File{/snippet}
        {#if doc.target.kind === 'remote'}
          <button
            type="button"
            onclick={saveCopy}
            disabled={!displayedSnapshot || savingCopy}>Save a copy</button
          >
        {/if}
        <button
          type="button"
          disabled={!picture || printing}
          title={`Print image (${modShortcut('P')})`}
          data-key={modBadge('P')}
          onclick={() => void printImage()}
          >{printing ? 'Preparing…' : 'Print'}</button
        >
      </Menu>
      <Menu>
        {#snippet trigger()}View{/snippet}
        <button type="button" aria-pressed={crosshair} onclick={toggleCrosshair}
          >Crosshair</button
        >
        <button
          type="button"
          title={`Fullscreen (${fullscreenShortcut})`}
          data-key={fullscreenShortcut}
          onclick={() => void onfullscreen(true)}>Fullscreen</button
        >
      </Menu>
      <button
        class:pressed={inspector}
        aria-pressed={inspector}
        onclick={() => (inspector = !inspector)}>Inspector</button
      >
      <button
        class:pressed={commentsOpen}
        aria-pressed={commentsOpen}
        title={`Comments (${altShortcut('C')})`}
        onclick={ontogglecomments}
        >{openCommentsCount
          ? `Comments (${openCommentsCount})`
          : 'Comments'}</button
      >
    </div>
  {/if}
  <div class="image-workspace">
    <div
      class="image-surface"
      class:panning
      class:grab={space}
      bind:this={surface}
      data-document-id={doc.id}
      role="application"
      aria-label="Image. Left click to sample a color, right drag to measure, and Space drag to pan."
      tabindex="-1"
      onpointerdown={pointerDown}
      onpointermove={pointerMove}
      onpointerup={pointerEnd}
      onpointercancel={pointerEnd}
      onlostpointercapture={pointerEnd}
      onpointerleave={() => queueSample(undefined)}
      oncontextmenu={contextMenu}
    >
      <canvas bind:this={canvas} aria-label={doc.name}></canvas>
      {#if picture && transform}
        <div
          class="image-overlay"
          style:left={`${transform.x}px`}
          style:top={`${transform.y}px`}
          style:width={`${picture.width * transform.scale}px`}
          style:height={`${picture.height * transform.scale}px`}
        >
          {#if crosshair && cursorPosition && !panning}
            <div
              class="image-guide horizontal"
              style:top={`${cursorPosition.y - transform.y}px`}
            ></div>
            <div
              class="image-guide vertical"
              style:left={`${cursorPosition.x - transform.x}px`}
            ></div>
          {/if}
          {#if selection}
            <div
              class="image-selection"
              style:left={`${selection.x * transform.scale}px`}
              style:top={`${selection.y * transform.scale}px`}
              style:width={`${selection.width * transform.scale}px`}
              style:height={`${selection.height * transform.scale}px`}
            ></div>
          {/if}
          {#if annotationRect}
            <div
              class="image-annotation-region"
              style:left={`${annotationRect.x * transform.scale}px`}
              style:top={`${annotationRect.y * transform.scale}px`}
              style:width={`${annotationRect.width * transform.scale}px`}
              style:height={`${annotationRect.height * transform.scale}px`}
            ></div>
          {/if}
          {#each imageComments as comment (comment.id)}
            <div
              class="image-comment-region"
              class:selected={selectedCommentId === comment.id}
              class:resolved={comment.status === 'resolved'}
              style:left={`${comment.anchor.rect.x * transform.scale}px`}
              style:top={`${comment.anchor.rect.y * transform.scale}px`}
              style:width={`${comment.anchor.rect.width * transform.scale}px`}
              style:height={`${comment.anchor.rect.height * transform.scale}px`}
            >
              <button
                type="button"
                class="image-comment-badge"
                title={`Comment ${comment.id}`}
                onpointerdown={(event) => event.stopPropagation()}
                onclick={(event) => {
                  event.stopPropagation();
                  onselectcomment(comment.id);
                }}>{comment.id}</button
              >
            </div>
          {/each}
        </div>
        {#if selection && !menu && !fullscreen}
          {@const currentSelection = selection}
          <SelectionActions
            x={Math.max(
              8,
              Math.min(
                viewport.width - 130,
                transform.x + currentSelection.x * transform.scale,
              ),
            )}
            y={Math.max(
              8,
              Math.min(
                viewport.height - 36,
                transform.y + currentSelection.y * transform.scale - 34,
              ),
            )}
            moveId={movableId}
            onadd={() => startSelectionComment(currentSelection)}
            onmove={() => moveToRegion(currentSelection)}
          />
        {/if}
      {:else}
        <div class="reader-empty image-empty">
          {#if ['opening', 'connecting', 'reading', 'downloading', 'ready'].includes(doc.status)}<div
              class="spinner"
            ></div>{/if}
          <h2>
            {doc.status === 'invalid'
              ? `Could not display ${noun}`
              : doc.status === 'unavailable'
                ? `${noun === 'image' ? 'Image' : 'Diagram'} unavailable`
                : `Opening ${noun}`}
          </h2>
          <p>{failure || doc.detail || doc.name}</p>
        </div>
      {/if}
      {#if menu}
        <div
          bind:this={menuEl}
          class="image-context-menu"
          role="menu"
          style:left={`${menu.x}px`}
          style:top={`${menu.y}px`}
        >
          {#if selection}
            {@const region = selection}
            <button
              role="menuitem"
              onclick={() => {
                menu = undefined;
                void copyImage(region);
              }}>Copy selection as image</button
            >
            <button
              role="menuitem"
              onclick={() => {
                void copy(selectionText(region));
                menu = undefined;
              }}>Copy selection coordinates</button
            >
            <button
              role="menuitem"
              onclick={() => {
                startSelectionComment(region);
              }}>Add comment…</button
            >
            <button
              role="menuitem"
              onclick={() => {
                selection = undefined;
                menu = undefined;
              }}>Clear selection</button
            >
            <div class="image-context-divider" role="separator"></div>
          {/if}
          <button
            role="menuitem"
            onclick={() => {
              menu = undefined;
              void copyImage();
            }}>Copy image</button
          >
          <button
            role="menuitem"
            disabled={!hover?.rgba}
            onclick={() => {
              if (hover) void copy(colorText(hover, colorFormat));
              menu = undefined;
            }}>Copy pixel color</button
          >
        </div>
      {/if}
    </div>
    {#if inspector && picture && !fullscreen}
      <ImageInspector
        name={doc.name}
        kind={doc.format}
        size={picture}
        bytes={imageBytes}
        {hover}
        {samples}
        {selection}
        bind:format={colorFormat}
        oncopy={copy}
        onclear={() => (samples = [])}
        onclose={() => (inspector = false)}
      />
    {/if}
    {@render commentsPanel?.()}
  </div>
  {#if fullscreen && picture && (hover || selection || copied)}
    {@render readout()}
  {/if}
  {#if printUrl}
    <div class="image-print-page" aria-hidden="true">
      <img
        bind:this={printImg}
        class="image-print-target"
        src={printUrl}
        alt={doc.name}
      />
    </div>
  {/if}
</section>

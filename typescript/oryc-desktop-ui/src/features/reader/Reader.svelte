<script lang="ts">
  import AppMenu from '../shell/AppMenu.svelte';
  import Menu from '../shell/Menu.svelte';
  import FooterToggle from '../shell/FooterToggle.svelte';
  import { useFooter } from '../shell/footer.svelte';
  import SidePanel from '../shell/SidePanel.svelte';
  import type { Snippet } from 'svelte';
  import { onMount, onDestroy, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { altShortcut, modBadge, modShortcut } from '../../lib/platform';
  import type { CommentDraft } from '../../lib/comments';
  import {
    commentAnchorSummary,
    commentDraftPreview,
  } from '../../lib/comments';
  import {
    clientRectToUnrotatedPercentRect,
    pdfTextSelectionFromDom,
    type PdfSelectionDraft,
  } from '../../lib/pdf/comments';
  import {
    Reader as Engine,
    type Outline,
    type PrintJob,
  } from '../../lib/pdf/reader';
  import type { Placement } from '../../lib/pdf/anchor';
  import type {
    CommentAnchor,
    DocumentInfo,
    PageColors,
    View,
  } from '../../lib/types';
  import SelectionActions from '../document/SelectionActions.svelte';
  import CitationPreview from './CitationPreview.svelte';
  import type { CitationPreview as Preview } from '../../lib/pdf/citations';
  let {
    doc,
    pageColors,
    recolorPages,
    onpagecolors,
    commentsOpen = false,
    commentsPanel,
    selectedCommentId = null,
    ontogglecomments = () => {},
    onstartcomment = () => {},
    onselectcomment = () => {},
    movableId,
    onmovecomment = () => {},
    onplaced = () => {},
    onerror,
    onbusy,
  }: {
    doc: DocumentInfo;
    pageColors: PageColors;
    recolorPages: boolean;
    onpagecolors: (value: PageColors) => void;
    commentsOpen?: boolean;
    commentsPanel?: Snippet;
    selectedCommentId?: string | null;
    ontogglecomments?: () => void;
    onstartcomment?: (draft: CommentDraft) => void;
    onselectcomment?: (commentId: string) => void;
    movableId?: string;
    onmovecomment?: (anchor: CommentAnchor) => void;
    onplaced?: (placements: Record<string, Placement>) => void;
    onerror: (id: string, message: string) => void;
    onbusy: (id: string, busy: boolean) => void;
  } = $props();
  let host = $state<HTMLDivElement>()!;
  let printPages = $state<HTMLDivElement>()!;
  let preview = $state<Preview>();
  let engine: Engine | undefined;
  let printProgress = $state<{ current: number; total: number }>();
  let printAbort: AbortController | undefined;
  let printJob: PrintJob | undefined;
  let afterPrintListener: (() => void) | undefined;
  let mounted = $state(false),
    page = $state(1),
    count = $state(0),
    canGoBack = $state(false),
    scale = $state(1),
    query = $state(''),
    showFind = $state(false),
    showOutline = $state(false),
    outline = $state<Outline[]>([]);
  let currentId = '';
  let currentKey = '';
  let displayedSnapshot = $state('');
  let savingCopy = $state(false);
  let running = 0;
  let sceneRevision = $state(0);
  let rotation = $state(0);
  let revealed = '';
  let navigated = '';
  let boxMode = $state(false);
  let selectionDraft = $state<PdfSelectionDraft>();
  let boxDrag = $state<{
    pointerId: number;
    page: number;
    pageBounds: { left: number; top: number; width: number; height: number };
    hostBounds: { left: number; top: number };
    startX: number;
    startY: number;
    currentX: number;
    currentY: number;
  }>();
  let openCommentsCount = $derived(
    doc.comments.filter((comment) => comment.status === 'open').length,
  );
  let pdfCommentsKey = $derived(
    `${JSON.stringify(
      doc.comments
        .filter(
          (comment) =>
            comment.anchor.kind === 'pdf' &&
            (comment.status === 'open' || comment.id === selectedCommentId),
        )
        .map((comment) => [comment.id, comment.status, comment.anchor]),
    )}|${selectedCommentId ?? ''}`,
  );
  let timer: ReturnType<typeof setTimeout>;
  let lastView: View | undefined;
  function changed() {
    if (!engine) return;
    page = engine.page;
    count = engine.count;
    canGoBack = engine.canGoBack;
    scale = engine.scale;
    rotation = engine.rotation;
    clearTimeout(timer);
    timer = setTimeout(() => void save(), 400);
  }
  export async function save() {
    if (engine && currentId && count) {
      lastView = engine.capture();
      await invoke('update_view', { id: currentId, view: lastView }).catch(
        () => {},
      );
    }
  }
  export async function revealComment(commentId: string) {
    await engine?.revealComment(commentId);
  }
  async function load(t: DocumentInfo, force = false) {
    if (!engine) return;
    if (!t.snapshot) {
      if (currentId !== t.id) {
        cancelPrint();
        ++running;
        await save();
        await engine.clear();
        currentId = t.id;
        currentKey = '';
        count = 0;
        canGoBack = false;
        displayedSnapshot = '';
      }
      return;
    }
    const key = `${t.id}:${t.snapshot}`;
    if (!force && key === currentKey) return;
    cancelPrint();
    currentKey = key;
    const sequence = ++running;
    onerror(t.id, '');
    onbusy(t.id, true);
    const same = currentId === t.id;
    const view = same && count ? engine.capture() : t.view;
    if (!same) {
      await save();
      await engine.clear();
      count = 0;
      canGoBack = false;
      displayedSnapshot = '';
      currentId = t.id;
    }
    const snapshot = t.snapshot;
    let leased = false;
    try {
      const bytes = new Uint8Array(
        await invoke<ArrayBuffer>('snapshot', { id: t.id, snapshot }),
      );
      leased = true;
      const committed = await engine.load(
        bytes,
        view,
        () => sequence === running && doc.id === t.id,
      );
      if (!committed) {
        await invoke('release_snapshot', { id: t.id, snapshot }).catch(
          () => {},
        );
        return;
      }
      displayedSnapshot = snapshot;
      sceneRevision++;
      await invoke('acknowledge', {
        id: t.id,
        generation: t.generation,
        snapshot,
        success: true,
        rendered: { kind: 'pdf', pages: engine.count },
      });
      onerror(t.id, '');
      outline = await engine.outline();
      changed();
    } catch (error) {
      if (sequence === running && same && count && t.confirmed)
        currentKey = `${t.id}:${t.confirmed}`;
      if (leased)
        await invoke('acknowledge', {
          id: t.id,
          generation: t.generation,
          snapshot,
          success: false,
        }).catch(() => {});
      if (sequence === running)
        onerror(t.id, `Could not display ${t.name}: ${String(error)}`);
    } finally {
      if (sequence === running) onbusy(t.id, false);
    }
  }
  $effect(() => {
    const colors = pageColors;
    const recolor = recolorPages;
    if (mounted) untrack(() => engine?.setPageColors(colors, recolor));
  });
  $effect(() => {
    if (mounted) {
      const t = doc;
      untrack(() => void load(t));
    }
  });
  $effect(() => {
    const annotation = doc.annotation;
    if (
      !sceneRevision ||
      !displayedSnapshot ||
      displayedSnapshot !== doc.confirmed ||
      annotation?.anchor.kind !== 'pdf'
    )
      return;
    const reveal = revealed !== annotation.token;
    revealed = annotation.token;
    return engine?.markPage(annotation.anchor, rotation, reveal);
  });
  $effect(() => {
    const navigation = doc.navigation;
    if (
      !sceneRevision ||
      displayedSnapshot !== doc.confirmed ||
      navigation?.anchor.kind !== 'pdf' ||
      navigation.token === navigated
    )
      return;
    navigated = navigation.token;
    engine?.showPage(navigation.anchor);
  });
  $effect(() => {
    const rev = sceneRevision;
    const key = pdfCommentsKey;
    if (!rev || !key) return;
    untrack(() =>
      engine?.setComments(
        doc.comments,
        selectedCommentId,
        onselectcomment,
        onplaced,
      ),
    );
  });
  function updateSelectionPill() {
    if (!host || boxMode || boxDrag) {
      selectionDraft = undefined;
      return;
    }
    selectionDraft =
      pdfTextSelectionFromDom(window.getSelection(), host, rotation) ??
      undefined;
  }
  function triggerSelectionComment() {
    if (!selectionDraft) return;
    const anchor = selectionDraft.anchor;
    onstartcomment({
      anchor,
      summary: commentAnchorSummary(anchor),
      preview: commentDraftPreview(anchor),
    });
    selectionDraft = undefined;
    window.getSelection()?.removeAllRanges();
  }
  function moveToSelection() {
    if (!selectionDraft) return;
    onmovecomment(selectionDraft.anchor);
    selectionDraft = undefined;
    window.getSelection()?.removeAllRanges();
  }
  function hostPointerDown(event: PointerEvent) {
    if (!boxMode || event.button !== 0 || !host) return;
    const target = event.target instanceof Element ? event.target : undefined;
    const pageEl = target?.closest<HTMLElement>('.page[data-page-number]');
    if (!pageEl) return;
    const pageNumber = Number(pageEl.dataset.pageNumber);
    if (!Number.isFinite(pageNumber) || pageNumber < 1) return;
    event.preventDefault();
    selectionDraft = undefined;
    const pageBounds = pageEl.getBoundingClientRect();
    const hostBounds = host.getBoundingClientRect();
    host.setPointerCapture(event.pointerId);
    boxDrag = {
      pointerId: event.pointerId,
      page: pageNumber,
      pageBounds: {
        left: pageBounds.left,
        top: pageBounds.top,
        width: pageBounds.width,
        height: pageBounds.height,
      },
      hostBounds: {
        left: hostBounds.left,
        top: hostBounds.top,
      },
      startX: event.clientX,
      startY: event.clientY,
      currentX: event.clientX,
      currentY: event.clientY,
    };
  }
  function hostPointerMove(event: PointerEvent) {
    if (!boxDrag || boxDrag.pointerId !== event.pointerId) return;
    boxDrag = { ...boxDrag, currentX: event.clientX, currentY: event.clientY };
  }
  function hostPointerUp(event: PointerEvent) {
    if (boxDrag && boxDrag.pointerId === event.pointerId) {
      const current = boxDrag;
      boxDrag = undefined;
      if (host?.hasPointerCapture(event.pointerId)) {
        host.releasePointerCapture(event.pointerId);
      }
      const left = Math.min(current.startX, event.clientX);
      const top = Math.min(current.startY, event.clientY);
      const right = Math.max(current.startX, event.clientX);
      const bottom = Math.max(current.startY, event.clientY);
      if (right - left >= 6 && bottom - top >= 6) {
        const rect = clientRectToUnrotatedPercentRect(
          { left, top, right, bottom },
          current.pageBounds,
          rotation,
        );
        if (rect) {
          boxMode = false;
          const anchor = {
            kind: 'pdf' as const,
            page: current.page,
            rect,
            rects: [],
            quote: null,
          };
          onstartcomment({
            anchor,
            summary: commentAnchorSummary(anchor),
          });
        }
      }
      return;
    }
    requestAnimationFrame(() => updateSelectionPill());
  }
  function hostPointerCancel(event: PointerEvent) {
    if (boxDrag && boxDrag.pointerId === event.pointerId) {
      boxDrag = undefined;
    }
  }
  onMount(() => {
    engine = new Engine(host, changed, (value) => {
      preview = value;
    });
    mounted = true;
  });
  onDestroy(() => {
    cancelPrint();
    clearTimeout(timer);
    void save();
    running++;
    onbusy(currentId, false);
    void engine?.clear();
  });
  function clearPrintJob() {
    if (afterPrintListener) {
      window.removeEventListener('afterprint', afterPrintListener);
      afterPrintListener = undefined;
    }
    printJob?.cleanup();
    printJob = undefined;
  }
  function cancelPrint() {
    printAbort?.abort();
    printAbort = undefined;
    printProgress = undefined;
    clearPrintJob();
  }
  async function printDocument() {
    if (!engine || !count || !printPages || printAbort) return;
    clearPrintJob();
    const abort = new AbortController();
    printAbort = abort;
    printProgress = { current: 1, total: count };
    try {
      const job = await engine.preparePrint(
        printPages,
        (current, total) => {
          if (!abort.signal.aborted) printProgress = { current, total };
        },
        abort.signal,
      );
      if (abort.signal.aborted) {
        job.cleanup();
        return;
      }
      printAbort = undefined;
      printProgress = undefined;
      printJob = job;
      const cleanup = () => {
        if (printJob === job) clearPrintJob();
      };
      afterPrintListener = cleanup;
      window.addEventListener('afterprint', cleanup, { once: true });
      window.print();
    } catch (error) {
      if (
        !abort.signal.aborted &&
        !(
          error instanceof Error && error.name === 'RenderingCancelledException'
        )
      ) {
        onerror(
          currentId,
          `Could not prepare PDF for printing: ${String(error)}`,
        );
      }
    } finally {
      if (printAbort === abort) {
        printAbort = undefined;
        printProgress = undefined;
      }
    }
  }
  useFooter(footer);

  async function saveCopy() {
    if (!displayedSnapshot || savingCopy) return;
    savingCopy = true;
    try {
      await invoke('save_to_local', {
        id: currentId,
        snapshot: displayedSnapshot,
        name: doc.name,
      });
    } catch (error) {
      onerror(currentId, `Could not save a copy: ${String(error)}`);
    } finally {
      savingCopy = false;
    }
  }
  export function print() {
    if (count) void printDocument();
  }
  function keyboard(event: KeyboardEvent) {
    if (
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey &&
      event.key === 'ArrowLeft' &&
      canGoBack
    ) {
      event.preventDefault();
      engine?.back();
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'b'
    ) {
      event.preventDefault();
      showOutline = !showOutline;
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'p'
    ) {
      event.preventDefault();
      if (count) void printDocument();
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      event.key.toLowerCase() === 'f'
    ) {
      event.preventDefault();
      showFind = true;
      setTimeout(
        () => document.querySelector<HTMLInputElement>('#find-input')?.focus(),
        0,
      );
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      (event.key === '+' || event.key === '=')
    ) {
      event.preventDefault();
      engine?.zoom(String(Math.min(5, scale * 1.1)));
    }
    if ((event.ctrlKey || event.metaKey) && event.key === '-') {
      event.preventDefault();
      engine?.zoom(String(Math.max(0.25, scale / 1.1)));
    }
    if (event.key === 'Escape') {
      if (printAbort) cancelPrint();
      showFind = false;
      boxMode = false;
      boxDrag = undefined;
      selectionDraft = undefined;
    }
  }
</script>

{#snippet footer()}
  <FooterToggle
    icon="dark"
    label="Night mode"
    pressed={pageColors === 'night'}
    onclick={() => onpagecolors(pageColors === 'night' ? 'original' : 'night')}
  />
{/snippet}

<svelte:window onkeydown={keyboard} />
<section class="reader">
  <div class="toolbar">
    <AppMenu />
    <div class="separator"></div>
    <button
      class:pressed={showOutline}
      onclick={() => (showOutline = !showOutline)}
      title={`Document outline (${modShortcut('B')})`}
      >☷ <span>Outline</span></button
    >
    <button
      class:pressed={showFind}
      onclick={() => (showFind = !showFind)}
      title={`Find (${modShortcut('F')})`}>⌕ <span>Find</span></button
    >
    <div class="separator"></div>
    <button
      onclick={() => engine?.back()}
      disabled={!canGoBack}
      title={`Back (${altShortcut('Left')})`}>← Back</button
    >
    <div class="separator"></div>
    <button
      onclick={() => engine?.navigate(page - 1)}
      disabled={!count || page <= 1}
      aria-label="Previous page">‹</button
    >
    <label class="page-field"
      ><input
        aria-label="Page number"
        type="number"
        min="1"
        max={count || 1}
        value={page}
        onchange={(e) => engine?.navigate(Number(e.currentTarget.value))}
      /><span>/ {count || '—'}</span></label
    >
    <button
      onclick={() => engine?.navigate(page + 1)}
      disabled={!count || page >= count}
      aria-label="Next page">›</button
    >
    <div class="separator"></div>
    <button
      onclick={() => engine?.zoom(String(Math.max(0.25, scale / 1.1)))}
      aria-label="Zoom out">−</button
    >
    <Menu triggerClass="zoom-menu" title="Zoom options">
      {#snippet trigger()}{Math.round(scale * 100)}%{/snippet}
      <label class="menu-field"
        >Zoom <input
          class="zoom-field"
          aria-label="Zoom percent"
          type="number"
          min="25"
          max="500"
          value={Math.round(scale * 100)}
          onchange={(e) =>
            engine?.zoom(String(Number(e.currentTarget.value) / 100))}
        /> %</label
      >
      <button type="button" onclick={() => engine?.zoom('page-width')}
        >Fit width</button
      >
      <button type="button" onclick={() => engine?.zoom('page-fit')}
        >Fit page</button
      >
      <button type="button" onclick={() => engine?.zoom('1')}
        >Actual size</button
      >
    </Menu>
    <button
      onclick={() => engine?.zoom(String(Math.min(5, scale * 1.1)))}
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
        disabled={!count || !!printProgress}
        title={`Print document (${modShortcut('P')})`}
        data-key={modBadge('P')}
        onclick={() => void printDocument()}
        >{printProgress ? 'Preparing…' : 'Print'}</button
      >
    </Menu>
    <Menu>
      {#snippet trigger()}View{/snippet}
      <button
        type="button"
        aria-pressed={pageColors === 'original'}
        title="Preserve the document's original colors"
        onclick={() => onpagecolors('original')}>Document colors</button
      >
      <button
        type="button"
        aria-pressed={pageColors === 'night'}
        title="Soft light text on dark gray, in every PDF; figure colors change"
        onclick={() => onpagecolors('night')}>Night mode</button
      >
      <button
        type="button"
        aria-pressed={pageColors === 'contrast'}
        title="White text on black, in every PDF; figure colors change"
        onclick={() => onpagecolors('contrast')}>High contrast</button
      >
      <div class="menu-divider" role="separator"></div>
      <button type="button" onclick={() => engine?.rotate()}
        >Rotate clockwise</button
      >
    </Menu>
    <button
      class:pressed={boxMode}
      aria-pressed={boxMode}
      disabled={!count}
      onclick={() => {
        boxMode = !boxMode;
        selectionDraft = undefined;
      }}
      title="Draw a comment box on the page">Box comment</button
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
  {#if showFind}<form
      class="find-bar"
      onsubmit={(e) => {
        e.preventDefault();
        engine?.search(query);
      }}
    >
      <input
        id="find-input"
        bind:value={query}
        placeholder="Find in document"
        aria-label="Search text"
      /><button type="submit">Next</button><button
        type="button"
        onclick={() => engine?.search(query, true)}>Previous</button
      ><button
        type="button"
        onclick={() => (showFind = false)}
        aria-label="Close search">×</button
      >
    </form>{/if}
  {#if printProgress}
    <div class="pdf-print-status" role="status">
      <span
        >Preparing page {printProgress.current} of {printProgress.total} for print…</span
      >
      <button type="button" onclick={cancelPrint}>Cancel</button>
    </div>
  {/if}
  <div class="reader-body">
    {#if showOutline}<SidePanel
        name="outline"
        side="left"
        label="Document outline"
        title="Outline"
        closeLabel="Close outline"
        onclose={() => (showOutline = false)}
      >
        <div class="outline-items">
          {#if !outline.length}<p class="muted">No outline in this PDF.</p>{/if}
          {#snippet branches(
            items: Outline[],
            depth: number,
          )}{#each items as item (item)}<button
                style:padding-left={`${12 + depth * 12}px`}
                onclick={() => engine?.destination(item.dest)}
                >{item.title}</button
              >{@render branches(item.items ?? [], depth + 1)}{/each}{/snippet}
          {@render branches(outline, 0)}
        </div>
      </SidePanel>{/if}
    <div
      class="pdf-host"
      class:night={pageColors === 'night'}
      class:contrast={pageColors === 'contrast'}
      class:pdf-comment-box-mode={boxMode}
      role="region"
      aria-label="PDF document"
      bind:this={host}
      onpointerdown={hostPointerDown}
      onpointermove={hostPointerMove}
      onpointerup={hostPointerUp}
      onpointercancel={hostPointerCancel}
      onscrollcapture={() => {
        if (selectionDraft) selectionDraft = undefined;
      }}
    >
      {#if preview}<CitationPreview
          {preview}
          {host}
          onaction={(action, label) => engine?.citation(action, label)}
        />{/if}
      {#if boxDrag}
        <div
          class="pdf-box-marquee"
          style:left={`${Math.min(boxDrag.startX, boxDrag.currentX) - boxDrag.hostBounds.left}px`}
          style:top={`${Math.min(boxDrag.startY, boxDrag.currentY) - boxDrag.hostBounds.top}px`}
          style:width={`${Math.abs(boxDrag.currentX - boxDrag.startX)}px`}
          style:height={`${Math.abs(boxDrag.currentY - boxDrag.startY)}px`}
        ></div>
      {/if}
      {#if selectionDraft && !boxMode}
        <SelectionActions
          x={selectionDraft.pillX}
          y={selectionDraft.pillY}
          moveId={movableId}
          onadd={triggerSelectionComment}
          onmove={moveToSelection}
        />
      {/if}
      {#if !count}<div class="reader-empty">
          {#if ['opening', 'connecting', 'reading', 'downloading', 'ready'].includes(doc.status)}<div
              class="spinner"
            ></div>{/if}
          <h2>
            {doc.status === 'disconnected'
              ? 'Connection needs attention'
              : doc.status === 'waiting'
                ? 'Waiting for PDF'
                : doc.status === 'invalid'
                  ? 'Could not display PDF'
                  : doc.status === 'unavailable'
                    ? 'PDF unavailable'
                    : 'Opening document'}
          </h2>
          <p>{doc.detail || doc.name}</p>
        </div>{/if}
    </div>
    {@render commentsPanel?.()}
  </div>
  <div class="pdf-print-pages" aria-hidden="true" bind:this={printPages}></div>
</section>

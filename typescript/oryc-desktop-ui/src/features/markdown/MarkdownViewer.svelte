<script lang="ts">
  import AppMenu from '../shell/AppMenu.svelte';
  import Menu from '../shell/Menu.svelte';
  import FooterToggle from '../shell/FooterToggle.svelte';
  import { useFooter } from '../shell/footer.svelte';
  import SidePanel from '../shell/SidePanel.svelte';
  import type { Snippet } from 'svelte';
  import { onDestroy, tick, untrack } from 'svelte';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import {
    altShortcut,
    modBadge,
    modShiftBadge,
    modShiftShortcut,
    modShortcut,
  } from '../../lib/platform';
  import {
    commentAnchorSummary,
    commentDraftPreview,
    type CommentDraft,
  } from '../../lib/comments';
  import { imageSize, type ImageFormat } from '../../lib/image/pixels';
  import { decodeText, readSvg } from '../../lib/image/svg';
  import {
    applyMarkdownComments,
    articleHeadings,
    findHeadingElement,
    markdownSelectionFromDom,
    syncMarkdownCommentSelection,
    type MarkdownSelectionDraft,
  } from '../../lib/markdown/comments';
  import {
    applyCodeMatchHighlights,
    applyFindHighlights,
    buildCodeTextIndex,
    buildFindIndex,
    clearCodeMatchHighlights,
    clearFindHighlights,
    matchCodeSelection,
    scrollRangeIntoView,
    searchFindIndex,
    updateActiveFindHighlight,
    type CodeTextIndex,
    type FindTextIndex,
    type MarkdownOutlineItem,
  } from '../../lib/markdown/find';
  import type { Comment, CommentAnchor, DocumentInfo } from '../../lib/types';
  import SelectionActions from '../document/SelectionActions.svelte';
  import MarkdownImageLightbox from './MarkdownImageLightbox.svelte';
  import './markdown.css';

  let {
    doc,
    fullscreen = false,
    commentsOpen = false,
    commentsPanel,
    selectedCommentId = null,
    ontogglecomments = () => {},
    onstartcomment = () => {},
    onselectcomment = () => {},
    movableId,
    onmovecomment = () => {},
    onfullscreen = async () => {},
    onerror,
    onbusy,
  }: {
    doc: DocumentInfo;
    fullscreen?: boolean;
    commentsOpen?: boolean;
    commentsPanel?: Snippet;
    selectedCommentId?: string | null;
    ontogglecomments?: () => void;
    onstartcomment?: (draft: CommentDraft) => void;
    onselectcomment?: (commentId: string) => void;
    movableId?: string;
    onmovecomment?: (anchor: CommentAnchor) => void;
    onfullscreen?: (value: boolean) => Promise<void>;
    onerror: (id: string, message: string) => void;
    onbusy: (id: string, busy: boolean) => void;
  } = $props();

  const initial = untrack(() => ({ id: doc.id, view: doc.view }));
  const decoder = new TextDecoder('utf-8', { fatal: true });
  const maxInlineAssets = 32;
  const maxInlineBytes = 32 * 1024 ** 2;
  const maxInlinePixels = 32 * 1024 ** 2;
  const minZoom = 0.5;
  const maxZoom = 2.5;
  const zoomStep = 0.1;
  const clampZoom = (value: number) =>
    Math.min(maxZoom, Math.max(minZoom, Math.round(value * 100) / 100));
  let parser: typeof import('../../lib/markdown/render') | undefined;
  let scroll = $state<HTMLElement>();
  let article = $state<HTMLElement>();
  let sourcePre = $state<HTMLElement>();
  let display = $state<{ html: string; text: string; snapshot: string }>();
  let source = $state(initial.view.markdown?.source ?? false);
  let wide = $state(initial.view.markdown?.wide ?? false);
  let zoom = $state(
    clampZoom(
      initial.view.markdown?.zoom &&
        Number.isFinite(initial.view.markdown.zoom) &&
        initial.view.markdown.zoom > 0
        ? initial.view.markdown.zoom
        : 1,
    ),
  );
  let showOutline = $state(false);
  let outline = $state<MarkdownOutlineItem[]>([]);
  let minOutlineLevel = $derived(
    outline.length ? Math.min(...outline.map((item) => item.level)) : 1,
  );
  let showFind = $state(false);
  let query = $state('');
  let findInput = $state<HTMLInputElement>();
  let findCount = $state(0);
  let findIndex = $state(-1);
  let findRanges: Range[] = [];
  let findIndexCache:
    { container: HTMLElement; sig: string; index: FindTextIndex } | undefined;
  let lastFindTrigger = '';
  let findTimer: ReturnType<typeof setTimeout> | undefined;
  let copied = $state(false);
  let savingCopy = $state(false);
  let exportingPdf = $state(false);
  let exportedPdf = $state(false);
  let selectionDraft = $state<MarkdownSelectionDraft>();
  let selectMode = $state<{
    block: HTMLElement;
    button: HTMLButtonElement;
    code: HTMLElement;
    index: CodeTextIndex;
  }>();
  const diagramSources = new SvelteMap<string, string>();
  const diagramDataUrls = new SvelteMap<string, string>();
  let expanded = $state<{
    key: string;
    src: string;
    alt: string;
    label: string;
    diagram: boolean;
  }>();
  let docSnapshot = $derived(doc.snapshot);
  let docAssetRoot = $derived(doc.asset_root);
  let docConfirmed = $derived(doc.confirmed);
  let annotationToken = $derived(doc.annotation?.token ?? null);
  let navigationToken = $derived(doc.navigation?.token ?? null);
  let openCommentsCount = $derived(
    doc.comments.filter((comment) => comment.status === 'open').length,
  );
  let commentsStructureKey = $derived(
    JSON.stringify(
      doc.comments
        .filter(
          (comment) =>
            comment.anchor.kind === 'markdown' &&
            (comment.status === 'open' || comment.id === selectedCommentId),
        )
        .map((comment) => [comment.id, comment.status, comment.anchor]),
    ),
  );
  let active = true;
  let sequence = 0;
  let requested = '';
  let revealed = '';
  let navigated = '';
  let saveTimer: ReturnType<typeof setTimeout>;
  let copyTimer: ReturnType<typeof setTimeout>;
  let exportTimer: ReturnType<typeof setTimeout>;
  let previewReady: Promise<void> = Promise.resolve();

  function fraction() {
    if (!scroll) return initial.view.markdown?.fraction ?? 0;
    const range = scroll.scrollHeight - scroll.clientHeight;
    return range > 0 ? Math.max(0, Math.min(1, scroll.scrollTop / range)) : 0;
  }

  function restore(at: number) {
    if (scroll)
      scroll.scrollTop =
        at * Math.max(0, scroll.scrollHeight - scroll.clientHeight);
  }

  export async function save() {
    if (!display) return;
    await invoke('update_view', {
      id: initial.id,
      view: {
        ...initial.view,
        markdown: { source, fraction: fraction(), wide, zoom },
      },
    }).catch(() => {});
  }

  function scheduleSave() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void save(), 350);
  }

  async function changeMode(value: boolean) {
    if (value === source) return;
    if (value && expanded) closeExpanded();
    const at = fraction();
    source = value;
    await tick();
    restore(at);
    scheduleSave();
  }

  async function changeWidth(value: boolean) {
    if (value === wide) return;
    const at = fraction();
    wide = value;
    await tick();
    restore(at);
    scheduleSave();
  }

  async function changeZoom(value: number) {
    const next = clampZoom(value);
    if (next === zoom) return;
    const at = fraction();
    zoom = next;
    selectionDraft = undefined;
    await tick();
    restore(at);
    scheduleSave();
  }

  function closeExpanded() {
    if (fullscreen) void onfullscreen(false);
    expanded = undefined;
  }

  function diagramDataUrl(key: string): string | undefined {
    const cached = diagramDataUrls.get(key);
    if (cached) return cached;
    const svg = diagramSources.get(key);
    if (!svg) return undefined;
    const encoded = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
    diagramDataUrls.set(key, encoded);
    return encoded;
  }

  function openMedia(image: HTMLImageElement) {
    const key = image.dataset.orycMediaKey;
    const diagram = image.dataset.orycMediaDiagram === '1';
    const src =
      (diagram && key ? diagramDataUrl(key) : undefined) ??
      image.getAttribute('src');
    if (!src || !key) return;
    expanded = {
      key,
      src,
      alt: image.alt,
      label: image.dataset.orycMediaLabel ?? '',
      diagram,
    };
  }

  function attachExpandControl(
    image: HTMLImageElement,
    key: string,
    label: string,
    diagram: boolean,
  ) {
    image.dataset.orycMediaKey = key;
    image.dataset.orycMediaLabel = label;
    image.dataset.orycMediaDiagram = diagram ? '1' : '0';
    let wrapper = image.parentElement;
    if (!wrapper || !wrapper.classList.contains('markdown-media')) {
      wrapper = document.createElement('span');
      wrapper.className = diagram
        ? 'markdown-media markdown-media-diagram'
        : 'markdown-media';
      image.replaceWith(wrapper);
      wrapper.append(image);
    }
    if (!wrapper.querySelector('button[data-oryc-expand]')) {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'markdown-media-expand';
      button.dataset.orycExpand = key;
      const text = diagram ? 'Expand diagram' : 'Expand image';
      button.title = text;
      button.setAttribute('aria-label', text);
      const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      svg.setAttribute('viewBox', '0 0 16 16');
      svg.setAttribute('width', '14');
      svg.setAttribute('height', '14');
      svg.setAttribute('fill', 'none');
      svg.setAttribute('stroke', 'currentColor');
      svg.setAttribute('stroke-width', '1.6');
      svg.setAttribute('stroke-linecap', 'round');
      svg.setAttribute('stroke-linejoin', 'round');
      svg.setAttribute('aria-hidden', 'true');
      for (const d of [
        'M2.5 6V2.5H6',
        'M10 2.5h3.5V6',
        'M13.5 10v3.5H10',
        'M6 13.5H2.5V10',
      ]) {
        const path = document.createElementNS(
          'http://www.w3.org/2000/svg',
          'path',
        );
        path.setAttribute('d', d);
        svg.append(path);
      }
      button.append(svg);
      wrapper.append(button);
    }
  }

  function headingElement(title: string) {
    return article && findHeadingElement(article, title);
  }
  function clearCodeSelectMode() {
    if (selectMode) {
      const { block, button } = selectMode;
      delete block.dataset.orycSelectMode;
      button.setAttribute('aria-pressed', 'false');
      button.textContent = 'Select';
      selectMode = undefined;
      const selection = window.getSelection();
      if (selection && !selection.isCollapsed && selection.rangeCount) {
        const range = selection.getRangeAt(0);
        if (
          block.contains(range.startContainer) ||
          block.contains(range.endContainer)
        ) {
          selection.removeAllRanges();
        }
      }
      selectionDraft = undefined;
    }
    clearCodeMatchHighlights();
  }
  function updateCodeMatchHighlights() {
    if (!selectMode) return;
    const { total, others } = matchCodeSelection(
      selectMode.index,
      window.getSelection(),
      selectMode.code,
    );
    applyCodeMatchHighlights(others);
    selectMode.button.textContent = total > 1 ? `Select (${total})` : 'Select';
  }
  function toggleCodeSelectMode(button: HTMLButtonElement) {
    const block = button.closest<HTMLElement>('.markdown-code');
    const code = block?.querySelector<HTMLElement>('code');
    if (!block || !code) return;
    if (selectMode?.block === block) {
      clearCodeSelectMode();
      return;
    }
    clearCodeSelectMode();
    block.dataset.orycSelectMode = '1';
    button.setAttribute('aria-pressed', 'true');
    selectMode = {
      block,
      button,
      code,
      index: buildCodeTextIndex(code),
    };
    selectionDraft = undefined;
    updateCodeMatchHighlights();
  }
  function updateSelectionPill() {
    if (source || !article || !scroll) {
      selectionDraft = undefined;
      return;
    }
    const selection = window.getSelection();
    if (selectMode && selection && selection.rangeCount) {
      const range = selection.getRangeAt(0);
      if (
        selectMode.block.contains(range.startContainer) ||
        selectMode.block.contains(range.endContainer)
      ) {
        selectionDraft = undefined;
        return;
      }
    }
    selectionDraft =
      markdownSelectionFromDom(selection, article, scroll) ?? undefined;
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
  export async function revealComment(comment: Comment) {
    if (source) {
      source = false;
      scheduleSave();
      await tick();
    }
    await tick();
    const target = article?.querySelector<HTMLElement>(
      `[data-comment-id="${CSS.escape(comment.id)}"]`,
    );
    if (target) {
      target.scrollIntoView({ block: 'center' });
      return;
    }
    if (comment.anchor.kind === 'markdown' && comment.anchor.heading) {
      headingElement(comment.anchor.heading)?.scrollIntoView({
        block: 'center',
      });
    }
  }

  async function load(t: DocumentInfo) {
    if (
      !t.snapshot ||
      t.snapshot === requested ||
      t.snapshot === display?.snapshot
    )
      return;
    const snapshot = (requested = t.snapshot);
    const current = ++sequence;
    const isCurrent = () => active && sequence === current;
    const args = { id: t.id, snapshot };
    let leased = false;
    onerror(t.id, '');
    onbusy(t.id, true);
    try {
      const buffer = await invoke<ArrayBuffer>('snapshot', args);
      leased = true;
      if (!isCurrent()) return;
      parser ??= await import('../../lib/markdown/render');
      if (!isCurrent()) return;
      const text = decoder.decode(buffer);
      const { html, headings } = parser.renderMarkdownDocument(text);
      const at = display ? fraction() : (t.view.markdown?.fraction ?? 0);
      outline = headings;
      display = { html, text, snapshot };
      await tick();
      if (!isCurrent()) return;
      restore(at);
      await invoke('acknowledge', {
        ...args,
        generation: t.generation,
        success: true,
        rendered: {
          kind: 'markdown',
          headings: headings.map((heading) => heading.title),
        },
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
        if (isCurrent())
          onerror(t.id, `Could not display ${t.name}: ${String(error)}`);
      }
    } finally {
      if (leased) await invoke('release_snapshot', args).catch(() => {});
      if (isCurrent()) onbusy(t.id, false);
    }
  }

  $effect(() => {
    if (docSnapshot) untrack(() => void load(doc));
  });

  $effect(() => {
    const token = annotationToken;
    const confirmed = docConfirmed;
    const content = display;
    const target = article;
    const inSource = source;
    if (!token || !content || content.snapshot !== confirmed) return;
    const annotation = untrack(() => doc.annotation);
    if (annotation?.anchor.kind !== 'markdown') return;
    if (inSource && revealed !== annotation.token) {
      source = false;
      scheduleSave();
      return;
    }
    if (!target || inSource) return;
    const { heading } = annotation.anchor;
    const element = headingElement(heading);
    if (!element) return;
    element.classList.add('oryc-marked-heading');
    if (revealed !== annotation.token) {
      revealed = annotation.token;
      element.scrollIntoView({ block: 'center' });
    }
    return () => element.classList.remove('oryc-marked-heading');
  });
  $effect(() => {
    const token = navigationToken;
    const confirmed = docConfirmed;
    const content = display;
    const inSource = source;
    if (
      !token ||
      !content ||
      content.snapshot !== confirmed ||
      token === navigated
    )
      return;
    const navigation = untrack(() => doc.navigation);
    if (navigation?.anchor.kind !== 'markdown') return;
    if (inSource) {
      source = false;
      scheduleSave();
      return;
    }
    const element = headingElement(navigation.anchor.heading);
    if (!element) return;
    navigated = navigation.token;
    element.scrollIntoView({ block: 'center' });
  });

  $effect(() => {
    // Changes to the root can make previously unresolved assets available.
    const root = docAssetRoot;
    const content = display;
    const target = article;
    if (!source && target && content)
      return untrack(() => mountPreview(target, root));
  });
  $effect(() => {
    const content = display;
    const target = article;
    const key = commentsStructureKey;
    if (!source && target && content && key) {
      return untrack(() =>
        applyMarkdownComments(
          target,
          doc.comments,
          selectedCommentId,
          onselectcomment,
        ),
      );
    }
  });
  $effect(() => {
    const content = display;
    const target = article;
    const selected = selectedCommentId;
    const key = commentsStructureKey;
    if (!source && target && content && key) {
      syncMarkdownCommentSelection(target, selected);
    }
  });

  function attachLoadingIndicator(image: HTMLImageElement, path: string) {
    const name = path.split('/').pop() || 'image';
    image.dataset.orycLoading = '1';
    const indicator = document.createElement('span');
    indicator.className = 'markdown-image-loading';
    indicator.setAttribute('role', 'status');
    const spinner = document.createElement('span');
    spinner.className = 'markdown-image-spinner';
    spinner.setAttribute('aria-hidden', 'true');
    const text = document.createElement('span');
    text.textContent = `Loading ${name}…`;
    indicator.append(spinner, text);
    image.after(indicator);
    return () => {
      delete image.dataset.orycLoading;
      indicator.remove();
    };
  }

  function mountPreview(target: HTMLElement, root: string | null) {
    const urls: string[] = [];
    let cancelled = false;
    const objectUrl = (blob: Blob) => {
      const url = URL.createObjectURL(blob);
      urls.push(url);
      return url;
    };
    async function loadImages() {
      const images = Array.from(
        target.querySelectorAll<HTMLImageElement>('img[data-oryc-image]'),
      );
      const cache = new SvelteMap<string, string>();
      type FetchResult =
        | { ok: true; bytes: ArrayBuffer; format: ImageFormat }
        | { ok: false; error: unknown };
      const pendingFetches = new SvelteMap<string, Promise<FetchResult>>();
      let bytesUsed = 0;
      let pixelsUsed = 0;
      const loadedKeys = new SvelteSet<string>();
      const clearLoading = new SvelteMap<number, () => void>();
      const validPaths: Array<{
        path: string;
        format: ImageFormat;
      }> = [];
      const seenPaths = new SvelteSet<string>();
      for (const [index, image] of images.entries()) {
        const original = image.dataset.orycImage ?? '';
        const path = parser?.relativePath(original);
        const format = path && parser?.imageFormat(path);
        if (path && format && index < maxInlineAssets) {
          clearLoading.set(index, attachLoadingIndicator(image, path));
          if (!seenPaths.has(path)) {
            seenPaths.add(path);
            validPaths.push({ path, format });
          }
        }
      }
      // Prefetch unique relative images with bounded concurrency to hide SFTP RTT.
      const queue = [...validPaths];
      const resolvers = new SvelteMap<string, (value: FetchResult) => void>();
      for (const item of queue) {
        pendingFetches.set(
          item.path,
          new Promise((resolve) => {
            resolvers.set(item.path, resolve);
          }),
        );
      }
      const workers = Array.from(
        { length: Math.min(4, queue.length) },
        async () => {
          while (!cancelled) {
            const next = queue.shift();
            if (!next) return;
            const resolve = resolvers.get(next.path);
            if (!resolve) continue;
            try {
              const bytes = await invoke<ArrayBuffer>('markdown_image', {
                id: initial.id,
                relative: next.path,
              });
              resolve({ ok: true, bytes, format: next.format });
            } catch (error) {
              resolve({ ok: false, error });
            }
          }
        },
      );
      for (const [index, image] of images.entries()) {
        if (cancelled) return;
        const original = image.dataset.orycImage ?? '';
        const path = parser?.relativePath(original);
        const format = path && parser?.imageFormat(path);
        const key = `image:${index}:${original}`;
        try {
          if (!path || !format)
            throw new Error('Use a relative PNG, JPEG, WebP, or SVG path');
          if (index >= maxInlineAssets)
            throw new Error('Inline image count limit reached');
          let url = cache.get(path);
          if (!url) {
            const pending = pendingFetches.get(path);
            let bytes: ArrayBuffer;
            let resolvedFormat = format;
            if (pending) {
              const outcome = await pending;
              if (!outcome.ok) throw outcome.error;
              bytes = outcome.bytes;
              resolvedFormat = outcome.format;
            } else {
              bytes = await invoke<ArrayBuffer>('markdown_image', {
                id: initial.id,
                relative: path,
              });
            }
            if (cancelled) return;
            bytesUsed += bytes.byteLength;
            if (resolvedFormat !== 'svg' && resolvedFormat !== 'mermaid') {
              const size = imageSize(bytes, resolvedFormat);
              pixelsUsed += size.width * size.height;
            }
            if (bytesUsed > maxInlineBytes || pixelsUsed > maxInlinePixels)
              throw new Error('Inline image size limit reached');
            url =
              resolvedFormat === 'svg'
                ? readSvg(decodeText(bytes)).url
                : objectUrl(
                    new Blob([bytes], { type: `image/${resolvedFormat}` }),
                  );
            cache.set(path, url);
          }
          clearLoading.get(index)?.();
          clearLoading.delete(index);
          image.decoding = 'async';
          image.src = url;
          attachExpandControl(image, key, original, false);
          loadedKeys.add(key);
          if (expanded?.key === key) {
            expanded = {
              ...expanded,
              src: url,
              alt: image.alt,
              label: original,
            };
          }
        } catch (error) {
          if (cancelled) return;
          clearLoading.get(index)?.();
          clearLoading.delete(index);
          image.removeAttribute('src');
          image.title = `${original} · ${String(error)}${root ? '' : ' (relative to the Markdown folder)'}`;
        }
      }
      await Promise.allSettled(workers);
      if (
        !cancelled &&
        expanded &&
        !expanded.diagram &&
        !loadedKeys.has(expanded.key)
      ) {
        closeExpanded();
      }
    }
    async function loadDiagrams() {
      const blocks = Array.from(
        target.querySelectorAll<HTMLElement>('pre[data-oryc-diagram]'),
      );
      if (!blocks.length) {
        if (expanded?.diagram) closeExpanded();
        return;
      }
      const { renderAsync } = await import('pele/lazy');
      const loadedKeys = new SvelteSet<string>();
      for (const [index, block] of blocks.entries()) {
        if (cancelled) return;
        try {
          if (index >= 20) throw new Error('Diagram count limit reached');
          const text = block.querySelector('code')?.textContent ?? '';
          const { svg } = await renderAsync(text, {
            links: false,
            images: false,
            limit: 16_384,
            outputLimit: 512 * 1024,
            maxEdges: 500,
          });
          if (cancelled) return;
          const image = document.createElement('img');
          image.className = 'markdown-diagram';
          image.alt = 'Mermaid diagram';
          const url = objectUrl(new Blob([svg], { type: 'image/svg+xml' }));
          image.src = url;
          block.replaceWith(image);
          const key = `diagram:${index}`;
          diagramSources.set(key, svg);
          diagramDataUrls.delete(key);
          attachExpandControl(image, key, 'Mermaid diagram', true);
          loadedKeys.add(key);
          if (expanded?.key === key) {
            const dataUrl = diagramDataUrl(key);
            if (dataUrl) expanded = { ...expanded, src: dataUrl };
          }
        } catch (error) {
          if (cancelled) return;
          const diagnostic = document.createElement('p');
          diagnostic.className = 'markdown-diagram-error';
          diagnostic.textContent = `Mermaid: ${String(error).slice(0, 400)}`;
          block.after(diagnostic);
        }
      }
      if (!cancelled && expanded?.diagram && !loadedKeys.has(expanded.key)) {
        closeExpanded();
      }
    }
    target.addEventListener('click', activate);
    const imagesDone = loadImages();
    const diagramsDone = loadDiagrams().catch((error) => {
      if (!cancelled)
        onerror(initial.id, `Could not render diagrams: ${String(error)}`);
    });
    previewReady = Promise.allSettled([imagesDone, diagramsDone]).then(
      () => {},
    );
    return () => {
      cancelled = true;
      target.removeEventListener('click', activate);
      for (const el of target.querySelectorAll('.markdown-diagram-error')) {
        el.remove();
      }
      for (const el of target.querySelectorAll('.markdown-image-loading')) {
        el.remove();
      }
      for (const img of target.querySelectorAll<HTMLImageElement>(
        'img[data-oryc-loading]',
      )) {
        delete img.dataset.orycLoading;
      }
      for (const url of urls) URL.revokeObjectURL(url);
      diagramSources.clear();
      diagramDataUrls.clear();
    };
  }

  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      copied = true;
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copied = false;
      }, 1400);
    } catch (error) {
      onerror(initial.id, `Could not copy: ${String(error)}`);
    }
  }

  function activate(event: MouseEvent) {
    if (!(event.target instanceof Element)) return;
    const selectButton = event.target.closest<HTMLButtonElement>(
      'button[data-oryc-select]',
    );
    if (selectButton) {
      event.preventDefault();
      event.stopPropagation();
      toggleCodeSelectMode(selectButton);
      return;
    }
    const copyButton = event.target.closest('[data-oryc-copy]');
    const code = copyButton
      ?.closest('.markdown-code')
      ?.querySelector('code')?.textContent;
    if (code !== undefined) {
      void copy(code);
      return;
    }
    const expandButton = event.target.closest<HTMLButtonElement>(
      'button[data-oryc-expand]',
    );
    if (expandButton) {
      event.preventDefault();
      event.stopPropagation();
      const image =
        expandButton.parentElement?.querySelector<HTMLImageElement>('img[src]');
      if (image) openMedia(image);
      return;
    }
    const link = event.target.closest<HTMLAnchorElement>('a[data-oryc-link]');
    if (link) {
      event.preventDefault();
      void follow(link.dataset.orycLink ?? '');
      return;
    }
    const media = event.target.closest<HTMLImageElement>(
      'img[data-oryc-media-key][src]',
    );
    if (media) {
      event.preventDefault();
      openMedia(media);
    }
  }

  async function follow(href: string) {
    if (!href || !parser) return;
    if (href.startsWith('#')) {
      const id = parser.headingId(href.slice(1));
      article?.querySelector(`#${CSS.escape(id)}`)?.scrollIntoView();
      return;
    }
    onerror(initial.id, '');
    try {
      if (/^https?:\/\//i.test(href)) {
        await invoke('open_markdown_url', { url: href });
      } else {
        const path = parser.relativePath(href);
        if (!path)
          throw new Error(
            'This link does not point to a relative file or web page',
          );
        await save();
        await invoke('open_markdown_link', { id: initial.id, relative: path });
      }
    } catch (error) {
      onerror(initial.id, `Could not open link: ${String(error)}`);
    }
  }

  async function saveCopy() {
    if (!display || savingCopy) return;
    savingCopy = true;
    try {
      await invoke('save_to_local', {
        id: initial.id,
        snapshot: display.snapshot,
        name: doc.name,
      });
    } catch (error) {
      onerror(initial.id, `Could not save a copy: ${String(error)}`);
    } finally {
      savingCopy = false;
    }
  }

  async function jumpToHeading(item: MarkdownOutlineItem) {
    if (source) {
      source = false;
      scheduleSave();
      await tick();
    }
    if (!article) return;
    const target =
      articleHeadings(article)[item.index] ??
      (item.id
        ? article.querySelector<HTMLElement>(`#${CSS.escape(item.id)}`)
        : null);
    target?.scrollIntoView({ block: 'start' });
    scheduleSave();
  }

  function findIndexFor(container: HTMLElement, sig: string): FindTextIndex {
    if (
      findIndexCache &&
      findIndexCache.container === container &&
      findIndexCache.sig === sig
    ) {
      return findIndexCache.index;
    }
    const index = buildFindIndex(container);
    findIndexCache = { container, sig, index };
    return index;
  }

  function runFind(scrollToActive: boolean, indexSig: string) {
    const container = source ? sourcePre : article;
    if (!showFind || !query || !container) {
      findRanges = [];
      findCount = 0;
      findIndex = -1;
      clearFindHighlights();
      return;
    }
    findRanges = searchFindIndex(findIndexFor(container, indexSig), query);
    findCount = findRanges.length;
    if (!findCount) {
      findIndex = -1;
      clearFindHighlights();
      return;
    }
    if (scrollToActive || findIndex < 0 || findIndex >= findCount) {
      findIndex = 0;
    }
    applyFindHighlights(findRanges, findIndex);
    if (scrollToActive && scroll) {
      scrollRangeIntoView(findRanges[findIndex]!, scroll);
    }
  }

  function stepFind(delta: number) {
    if (!query) return;
    if (findTimer !== undefined) {
      clearTimeout(findTimer);
      findTimer = undefined;
      const sig = `${display?.snapshot ?? ''}:${source}:${commentsStructureKey}`;
      lastFindTrigger = `${query}\0${source}`;
      runFind(true, sig);
      return;
    }
    if (!findRanges.length) {
      const sig = `${display?.snapshot ?? ''}:${source}:${commentsStructureKey}`;
      runFind(true, sig);
      return;
    }
    findIndex = (findIndex + delta + findRanges.length) % findRanges.length;
    updateActiveFindHighlight(findRanges, findIndex);
    if (scroll) {
      scrollRangeIntoView(findRanges[findIndex]!, scroll);
    }
  }

  async function openFind() {
    showFind = true;
    await tick();
    findInput?.focus();
    findInput?.select();
  }

  function closeFind() {
    clearTimeout(findTimer);
    findTimer = undefined;
    showFind = false;
    findRanges = [];
    findCount = 0;
    findIndex = -1;
    findIndexCache = undefined;
    lastFindTrigger = '';
    clearFindHighlights();
  }

  async function prepareForPrint() {
    if (!source && article) {
      await Promise.race([
        previewReady,
        new Promise((resolve) => setTimeout(resolve, 10000)),
      ]);
      const deadline = Date.now() + 3000;
      while (
        active &&
        article &&
        article.querySelector('img[data-oryc-loading="1"]') &&
        Date.now() < deadline
      ) {
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      if (article) {
        const images = Array.from(
          article.querySelectorAll<HTMLImageElement>('img[src]'),
        );
        for (const image of images) {
          image.loading = 'eager';
        }
        await Promise.race([
          Promise.allSettled(
            images.map((image) =>
              image.decode ? image.decode() : Promise.resolve(),
            ),
          ),
          new Promise((resolve) => setTimeout(resolve, 2000)),
        ]);
      }
    }
    await Promise.race([
      new Promise<void>((resolve) => requestAnimationFrame(() => resolve())),
      new Promise<void>((resolve) => setTimeout(resolve, 50)),
    ]);
  }

  $effect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    let inFlightToken = '';
    const self = getCurrentWebviewWindow();
    void self
      .listen<string>('prepare-export-pdf', (event) => {
        const token = event.payload;
        if (inFlightToken === token) return;
        inFlightToken = token;
        void (async () => {
          try {
            await prepareForPrint();
          } finally {
            await invoke('finish_prepare_export', {
              token,
            }).catch(() => {});
          }
        })();
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  async function printDocument() {
    if (!display) return;
    await prepareForPrint();
    if (!active) return;
    window.print();
  }

  export function print() {
    if (display) void printDocument();
  }

  export async function exportPdf() {
    if (!display || exportingPdf) return;
    exportingPdf = true;
    try {
      await prepareForPrint();
      if (!active) return;
      const saved = await invoke<boolean>('export_pdf', { name: doc.name });
      if (saved && active) {
        exportedPdf = true;
        clearTimeout(exportTimer);
        exportTimer = setTimeout(() => {
          exportedPdf = false;
        }, 2000);
      }
    } catch (error) {
      onerror(doc.id, String(error));
    } finally {
      exportingPdf = false;
    }
  }

  function keyboard(event: KeyboardEvent) {
    if (expanded) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
      event.preventDefault();
      void openFind();
    } else if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'b'
    ) {
      event.preventDefault();
      showOutline = !showOutline;
    } else if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      event.key.toLowerCase() === 'p'
    ) {
      event.preventDefault();
      if (display) {
        if (event.shiftKey) void exportPdf();
        else void printDocument();
      }
    } else if (
      (event.ctrlKey || event.metaKey) &&
      (event.key === '+' || event.key === '=' || event.code === 'NumpadAdd')
    ) {
      event.preventDefault();
      if (display) void changeZoom(zoom + zoomStep);
    } else if (
      (event.ctrlKey || event.metaKey) &&
      (event.key === '-' ||
        event.key === '_' ||
        event.code === 'NumpadSubtract')
    ) {
      event.preventDefault();
      if (display) void changeZoom(zoom - zoomStep);
    } else if (
      (event.ctrlKey || event.metaKey) &&
      (event.key === '0' || event.code === 'Numpad0')
    ) {
      event.preventDefault();
      if (display) void changeZoom(1);
    } else if (event.key === 'Escape') {
      if (showFind) closeFind();
      else if (selectMode) clearCodeSelectMode();
    }
  }

  $effect(() => {
    const mode = selectMode;
    const inSource = source;
    const target = article;
    const commentsSig = commentsStructureKey;
    if (!mode || inSource || !target || !target.contains(mode.block)) {
      untrack(() => clearCodeSelectMode());
      return;
    }
    if (commentsSig) {
      mode.index = buildCodeTextIndex(mode.code);
      untrack(() => updateCodeMatchHighlights());
    }
    const onSelectionChange = () => updateCodeMatchHighlights();
    document.addEventListener('selectionchange', onSelectionChange);
    return () => {
      document.removeEventListener('selectionchange', onSelectionChange);
    };
  });

  $effect(() => {
    const scroller = scroll;
    if (!scroller) return;
    let wheelFrame = 0;
    let pendingDelta = 0;
    const onWheel = (event: WheelEvent) => {
      if (!(event.ctrlKey || event.metaKey) || !event.deltaY) return;
      event.preventDefault();
      if (!display) return;
      pendingDelta +=
        event.deltaY *
        (event.deltaMode === 1
          ? 16
          : event.deltaMode === 2
            ? scroller.clientHeight
            : 1);
      if (wheelFrame) return;
      wheelFrame = requestAnimationFrame(() => {
        wheelFrame = 0;
        const delta = pendingDelta;
        pendingDelta = 0;
        if (!delta || !active) return;
        void changeZoom(zoom * Math.exp(-delta * 0.001));
      });
    };
    scroller.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      scroller.removeEventListener('wheel', onWheel);
      cancelAnimationFrame(wheelFrame);
    };
  });

  $effect(() => {
    const visible = showFind;
    const term = query;
    const inSource = source;
    const content = display;
    const container = inSource ? sourcePre : article;
    const commentsSig = commentsStructureKey;
    clearTimeout(findTimer);
    findTimer = undefined;
    if (!visible || !term || !content || !container || !commentsSig) {
      untrack(() => {
        findRanges = [];
        findCount = 0;
        findIndex = -1;
        if (!visible || !content) findIndexCache = undefined;
        if (!visible || !term) lastFindTrigger = '';
        clearFindHighlights();
      });
      return;
    }
    const indexSig = `${content.snapshot}:${inSource}:${commentsSig}`;
    const trigger = `${term}\0${inSource}`;
    const shouldScroll = trigger !== lastFindTrigger;
    const typingChange =
      shouldScroll && lastFindTrigger.endsWith(`\0${inSource}`);
    if (typingChange) {
      findTimer = setTimeout(() => {
        findTimer = undefined;
        lastFindTrigger = trigger;
        runFind(true, indexSig);
      }, 65);
    } else {
      lastFindTrigger = trigger;
      untrack(() => runFind(shouldScroll, indexSig));
    }
  });

  onDestroy(() => {
    active = false;
    clearTimeout(findTimer);
    clearFindHighlights();
    clearCodeSelectMode();
    diagramSources.clear();
    diagramDataUrls.clear();
    if (fullscreen) void onfullscreen(false);
    clearTimeout(saveTimer);
    clearTimeout(copyTimer);
    clearTimeout(exportTimer);
    void save();
  });
  useFooter(footer);
</script>

{#snippet footer()}
  <FooterToggle
    icon="wide"
    label="Wide"
    pressed={wide}
    onclick={() => void changeWidth(!wide)}
  />
{/snippet}

<svelte:window onkeydown={keyboard} />
<section class="markdown-viewer">
  <div class="toolbar" aria-label="Markdown view">
    <AppMenu />
    <div class="separator"></div>
    <button
      class:pressed={showOutline}
      aria-pressed={showOutline}
      onclick={() => (showOutline = !showOutline)}
      title={`Document outline (${modShortcut('B')})`}
      >☷ <span>Outline</span></button
    >
    <button
      class:pressed={showFind}
      aria-pressed={showFind}
      onclick={() => (showFind ? closeFind() : void openFind())}
      title={`Find (${modShortcut('F')})`}>⌕ <span>Find</span></button
    >
    <div class="separator"></div>
    <button
      class:pressed={!source}
      aria-pressed={!source}
      onclick={() => void changeMode(false)}>Preview</button
    >
    <button
      class:pressed={source}
      aria-pressed={source}
      onclick={() => void changeMode(true)}>Source</button
    >
    <div class="separator"></div>
    <button
      disabled={!display || zoom <= minZoom}
      title={`Zoom out (${modShortcut('-')})`}
      aria-label="Zoom out"
      onclick={() => void changeZoom(zoom - zoomStep)}>−</button
    >
    <Menu triggerClass="markdown-zoom" title="Zoom options">
      {#snippet trigger()}{Math.round(zoom * 100)}%{/snippet}
      <button
        type="button"
        disabled={!display}
        data-key={modBadge('0')}
        onclick={() => void changeZoom(1)}>Actual size</button
      >
    </Menu>
    <button
      disabled={!display || zoom >= maxZoom}
      title={`Zoom in (${modShortcut('+')})`}
      aria-label="Zoom in"
      onclick={() => void changeZoom(zoom + zoomStep)}>+</button
    >
    <div class="toolbar-spacer"></div>
    {#if copied}<span class="muted" role="status">Copied</span>{/if}
    {#if exportedPdf}<span class="muted" role="status">Exported PDF</span>{/if}
    <Menu>
      {#snippet trigger()}File{/snippet}
      <button
        type="button"
        disabled={!display}
        onclick={() => {
          if (display) void copy(display.text);
        }}>Copy source</button
      >
      {#if doc.target.kind === 'remote'}
        <button
          type="button"
          disabled={!display || savingCopy}
          onclick={saveCopy}>Save a copy</button
        >
      {/if}
      <button
        type="button"
        disabled={!display || exportingPdf}
        title={`Export rendered document to PDF (${modShiftShortcut('P')})`}
        data-key={modShiftBadge('P')}
        onclick={() => void exportPdf()}
        >{exportingPdf ? 'Exporting…' : 'Export PDF'}</button
      >
      <button
        type="button"
        disabled={!display}
        title={`Print document (${modShortcut('P')})`}
        data-key={modBadge('P')}
        onclick={() => void printDocument()}>Print</button
      >
    </Menu>
    <Menu>
      {#snippet trigger()}View{/snippet}
      <button
        type="button"
        aria-pressed={!wide}
        title="Standard reading width"
        onclick={() => void changeWidth(false)}>Standard</button
      >
      <button
        type="button"
        aria-pressed={wide}
        title="Wide reading width"
        onclick={() => void changeWidth(true)}>Wide</button
      >
    </Menu>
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
  {#if showFind}
    <form
      class="find-bar"
      onsubmit={(event) => {
        event.preventDefault();
        stepFind(1);
      }}
    >
      <input
        id="find-input"
        bind:this={findInput}
        bind:value={query}
        placeholder="Find in document"
        aria-label="Search text"
        onkeydown={(event) => {
          if (event.key === 'Enter' && event.shiftKey) {
            event.preventDefault();
            stepFind(-1);
          }
        }}
      />
      {#if query}
        <span class="find-count muted" role="status">
          {findCount ? `${findIndex + 1} / ${findCount}` : '0 / 0'}
        </span>
      {/if}
      <button type="submit" disabled={!findCount}>Next</button>
      <button type="button" disabled={!findCount} onclick={() => stepFind(-1)}
        >Previous</button
      >
      <button type="button" onclick={closeFind} aria-label="Close search"
        >×</button
      >
    </form>
  {/if}
  <div class="reader-body">
    {#if showOutline}
      <SidePanel
        name="outline"
        side="left"
        label="Document outline"
        title="Outline"
        closeLabel="Close outline"
        onclose={() => (showOutline = false)}
      >
        <div class="outline-items">
          {#if !outline.length}
            <p class="muted">No headings in this document.</p>
          {/if}
          {#each outline as item (`${item.index}:${item.id}`)}
            <button
              type="button"
              style:padding-left={`${12 + (item.level - minOutlineLevel) * 12}px`}
              onclick={() => void jumpToHeading(item)}>{item.title}</button
            >
          {/each}
        </div>
      </SidePanel>
    {/if}
    <div
      class="markdown-scroll"
      style:--md-zoom={zoom}
      bind:this={scroll}
      onscroll={() => {
        scheduleSave();
        if (selectionDraft) selectionDraft = undefined;
      }}
    >
      {#if display}
        {#if source}
          <pre
            class="markdown-source"
            class:wide
            bind:this={sourcePre}>{display.text}</pre>
        {:else}
          {#key `${docAssetRoot ?? ''}:${display.snapshot}`}
            <article
              class="markdown-preview"
              class:wide
              bind:this={article}
              onpointerup={() =>
                requestAnimationFrame(() => updateSelectionPill())}
            >
              <!-- eslint-disable-next-line svelte/no-at-html-tags -- Parsed by markdown-it with raw HTML disabled. -->
              {@html display.html}
            </article>
          {/key}
          {#if selectionDraft}
            <SelectionActions
              x={selectionDraft.pillX}
              y={selectionDraft.pillY}
              moveId={movableId}
              onadd={triggerSelectionComment}
              onmove={moveToSelection}
            />
          {/if}
        {/if}
      {:else}
        <div class="reader-empty">
          <h2>
            {doc.status === 'invalid'
              ? 'Could not display Markdown'
              : 'Opening Markdown'}
          </h2>
          <p>{doc.detail || doc.name}</p>
        </div>
      {/if}
    </div>
    {@render commentsPanel?.()}
  </div>
  {#if expanded}
    <MarkdownImageLightbox
      src={expanded.src}
      alt={expanded.alt}
      label={expanded.label}
      diagram={expanded.diagram}
      {fullscreen}
      {onfullscreen}
      onclose={closeExpanded}
    />
  {/if}
</section>

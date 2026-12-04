<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { invoke } from '@tauri-apps/api/core';
  import { imageSize } from '../../lib/image/pixels';
  import type { DocumentInfo } from '../../lib/types';
  import './markdown.css';

  let {
    doc,
    onerror,
    onbusy,
  }: {
    doc: DocumentInfo;
    onerror: (id: string, message: string) => void;
    onbusy: (id: string, busy: boolean) => void;
  } = $props();

  const initial = untrack(() => ({ id: doc.id, view: doc.view }));
  const decoder = new TextDecoder('utf-8', { fatal: true });
  const maxInlineAssets = 32;
  const maxInlineBytes = 32 * 1024 ** 2;
  const maxInlinePixels = 32 * 1024 ** 2;
  let parser: typeof import('../../lib/markdown/render') | undefined;
  let scroll = $state<HTMLElement>();
  let article = $state<HTMLElement>();
  let display = $state<{ html: string; text: string; snapshot: string }>();
  let source = $state(initial.view.markdown?.source ?? false);
  let copied = $state(false);
  let savingCopy = $state(false);
  let active = true;
  let sequence = 0;
  let requested = '';
  let revealed = '';
  let navigated = '';
  let saveTimer: ReturnType<typeof setTimeout>;
  let copyTimer: ReturnType<typeof setTimeout>;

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
      view: { ...initial.view, markdown: { source, fraction: fraction() } },
    }).catch(() => {});
  }

  function scheduleSave() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void save(), 350);
  }

  async function changeMode(value: boolean) {
    if (value === source) return;
    const at = fraction();
    source = value;
    await tick();
    restore(at);
    scheduleSave();
  }

  function headings(root: HTMLElement | DocumentFragment) {
    return Array.from(
      root.querySelectorAll<HTMLElement>('h1, h2, h3, h4, h5, h6'),
    );
  }
  function headingElement(title: string) {
    return (
      article &&
      headings(article).find((node) => node.textContent?.trim() === title)
    );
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
      const html = parser.renderMarkdown(text);
      const outline = document.createElement('template');
      outline.innerHTML = html;
      await invoke('acknowledge', {
        ...args,
        generation: t.generation,
        success: true,
        rendered: {
          kind: 'markdown',
          headings: headings(outline.content).map(
            (heading) => heading.textContent?.trim() ?? '',
          ),
        },
      });
      leased = false;
      if (!isCurrent()) return;
      const at = display ? fraction() : (t.view.markdown?.fraction ?? 0);
      display = { html, text, snapshot };
      await tick();
      if (isCurrent()) restore(at);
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
    const snapshot = doc.snapshot;
    if (snapshot) untrack(() => void load(doc));
  });

  $effect(() => {
    const annotation = doc.annotation;
    if (
      !display ||
      display.snapshot !== doc.confirmed ||
      annotation?.anchor.kind !== 'markdown'
    )
      return;
    if (source && revealed !== annotation.token) {
      source = false;
      scheduleSave();
      return;
    }
    if (!article || source) return;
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
    const navigation = doc.navigation;
    if (
      !display ||
      display.snapshot !== doc.confirmed ||
      navigation?.anchor.kind !== 'markdown' ||
      navigation.token === navigated
    )
      return;
    if (source) {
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
    const root = doc.asset_root;
    const content = display;
    const target = article;
    if (!source && target && content) return mountPreview(target, root);
  });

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
      let bytesUsed = 0;
      let pixelsUsed = 0;
      for (const [index, image] of images.entries()) {
        if (cancelled) return;
        const original = image.dataset.orycImage ?? '';
        const path = parser?.relativePath(original);
        const format = path && parser?.imageFormat(path);
        try {
          if (!path || !format)
            throw new Error('Use a relative PNG, JPEG, or WebP path');
          if (index >= maxInlineAssets)
            throw new Error('Inline image count limit reached');
          let url = cache.get(path);
          if (!url) {
            const bytes = await invoke<ArrayBuffer>('markdown_image', {
              id: initial.id,
              relative: path,
            });
            if (cancelled) return;
            const size = imageSize(bytes, format);
            bytesUsed += bytes.byteLength;
            pixelsUsed += size.width * size.height;
            if (bytesUsed > maxInlineBytes || pixelsUsed > maxInlinePixels)
              throw new Error('Inline image size limit reached');
            url = objectUrl(new Blob([bytes], { type: `image/${format}` }));
            cache.set(path, url);
          }
          image.loading = 'lazy';
          image.decoding = 'async';
          image.src = url;
        } catch (error) {
          if (cancelled) return;
          image.removeAttribute('src');
          image.title = `${original} · ${String(error)}${root ? '' : ' (relative to the Markdown folder)'}`;
        }
      }
    }
    async function loadDiagrams() {
      const blocks = Array.from(
        target.querySelectorAll<HTMLElement>('pre[data-oryc-diagram]'),
      );
      if (!blocks.length) return;
      const { renderAsync } = await import('pele/lazy');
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
          image.src = objectUrl(new Blob([svg], { type: 'image/svg+xml' }));
          block.replaceWith(image);
        } catch (error) {
          if (cancelled) return;
          const diagnostic = document.createElement('p');
          diagnostic.className = 'markdown-diagram-error';
          diagnostic.textContent = `Mermaid: ${String(error).slice(0, 400)}`;
          block.after(diagnostic);
        }
      }
    }
    target.addEventListener('click', activate);
    void loadImages();
    void loadDiagrams().catch((error) => {
      if (!cancelled)
        onerror(initial.id, `Could not render diagrams: ${String(error)}`);
    });
    return () => {
      cancelled = true;
      target.removeEventListener('click', activate);
      for (const url of urls) URL.revokeObjectURL(url);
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
    const button = event.target.closest('[data-oryc-copy]');
    const code = button?.parentElement?.querySelector('code')?.textContent;
    if (code !== undefined) {
      void copy(code);
      return;
    }
    const link = event.target.closest<HTMLAnchorElement>('a[data-oryc-link]');
    if (!link) return;
    event.preventDefault();
    void follow(link.dataset.orycLink ?? '');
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

  onDestroy(() => {
    active = false;
    clearTimeout(saveTimer);
    clearTimeout(copyTimer);
    void save();
  });
</script>

<section class="markdown-viewer">
  <div class="toolbar" aria-label="Markdown view">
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
    <div class="toolbar-spacer"></div>
    {#if copied}<span class="muted" role="status">Copied</span>{/if}
    <button
      disabled={!display}
      onclick={() => {
        if (display) void copy(display.text);
      }}>Copy source</button
    >
    {#if doc.target.kind === 'remote'}
      <button disabled={!display || savingCopy} onclick={saveCopy}
        >Save a copy</button
      >
    {/if}
  </div>
  <div class="markdown-scroll" bind:this={scroll} onscroll={scheduleSave}>
    {#if display}
      {#if source}
        <pre class="markdown-source">{display.text}</pre>
      {:else}
        {#key doc.asset_root}
          <article class="markdown-preview" bind:this={article}>
            <!-- eslint-disable-next-line svelte/no-at-html-tags -- Parsed by markdown-it with raw HTML disabled. -->
            {@html display.html}
          </article>
        {/key}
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
</section>

<script lang="ts">
  import { onMount, onDestroy, tick, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import type { UnlistenFn } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import pdfIcon from '../../../rust/oryc-desktop/icons/pdf.ico?url';
  import markdownIcon from '../../../rust/oryc-desktop/icons/markdown.ico?url';
  import imageIcon from '../../../rust/oryc-desktop/icons/image.ico?url';
  import Mark from './features/brand/Mark.svelte';
  import Wordmark from './features/brand/Wordmark.svelte';
  import AppMenu, { provideAppActions } from './features/shell/AppMenu.svelte';
  import DocumentViewer from './features/document/DocumentViewer.svelte';
  import StatusBar from './features/reader/StatusBar.svelte';
  import { provideFooter } from './features/shell/footer.svelte';
  import Connection from './features/connection/Connection.svelte';
  import Authentication from './features/connection/Authentication.svelte';
  import { modBadge } from './lib/platform';
  import type { State, Target, Settings, PageColors } from './lib/types';

  function recentIcon(name: string) {
    if (/\.(?:md|markdown)$/i.test(name)) return markdownIcon;
    if (/\.(?:png|jpe?g|webp|svg|mmd|mermaid)$/i.test(name)) return imageIcon;
    return pdfIcon;
  }

  let workspace = $state<State>({
    document: null,
    challenges: [],
    recents: [],
    settings: {
      poll_ms: 1000,
      verify_ms: 15000,
      max_mb: 250,
      theme: 'dark',
      page_colors: 'original',
    },
    warning: null,
    recolor_pages: false,
  });
  let document = $derived(workspace.document);
  let connection = $state(false),
    connectionOwner = $state(''),
    settingsOpen = $state(false),
    error = $state(''),
    ready = $state(false),
    appVersion = $state('');
  let draft = $state<Settings>({
    poll_ms: 1000,
    verify_ms: 15000,
    max_mb: 250,
    theme: 'dark',
    page_colors: 'original',
  });
  let reader = $state<DocumentViewer>();
  let imageFullscreen = $state(false);
  async function setImageFullscreen(value: boolean) {
    try {
      await getCurrentWindow().setFullscreen(value);
      imageFullscreen = value;
    } catch (error) {
      fail(String(error));
    }
  }
  $effect(() => {
    const root = globalThis.document?.documentElement;
    if (!root) return;
    root.classList.toggle('light', workspace.settings.theme === 'light');
    root.classList.toggle(
      'follow-system',
      workspace.settings.theme === 'system',
    );
  });
  async function revealWindow() {
    await tick();
    await Promise.race([
      new Promise<void>((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
      ),
      new Promise<void>((resolve) => setTimeout(resolve, 64)),
    ]);
    await invoke('reveal_window');
  }
  $effect(() => {
    if (imageFullscreen && (!document || document.format === 'pdf'))
      void setImageFullscreen(false);
  });
  let readerFeedback = $state({ id: '', rendering: false, error: '', line: 0 });
  function readerBusy(id: string, rendering: boolean) {
    if (id === document?.id)
      readerFeedback = {
        ...(readerFeedback.id === id ? readerFeedback : { error: '', line: 0 }),
        id,
        rendering,
      };
  }
  function readerFailure(id: string, message: string, line = 0) {
    if (id === document?.id)
      readerFeedback = {
        id,
        error: message,
        line,
        rendering: readerFeedback.id === id && readerFeedback.rendering,
      };
  }
  // Putting back the version on screen renders nothing, so nothing else would
  // clear the error about the broken one.
  let watching = false;
  $effect(() => {
    const now = document?.status === 'watching';
    if (now && !watching)
      untrack(
        () => (readerFeedback = { ...readerFeedback, error: '', line: 0 }),
      );
    watching = now;
  });
  // Light the header mark's eye briefly when the open document gets a new revision.
  let updated = $state(false);
  let seen: { id: string; revision: string | null } | null = null;
  let updatedTimer: ReturnType<typeof setTimeout> | undefined;
  function noteRevision(next: State['document']) {
    const changed =
      !!next?.confirmed &&
      seen?.id === next.id &&
      !!seen.revision &&
      seen.revision !== next.confirmed;
    if (changed || seen?.id !== next?.id) {
      clearTimeout(updatedTimer);
      updated = changed;
      if (changed) updatedTimer = setTimeout(() => (updated = false), 3000);
    }
    seen = next && {
      id: next.id,
      revision: next.confirmed ?? (seen?.id === next.id ? seen.revision : null),
    };
  }
  const unlisten: UnlistenFn[] = [];
  let lastTitle = '',
    closing = false;
  let alive = true,
    fetching = false,
    dirty = false;
  function fail(message: string) {
    error = message;
  }
  async function refresh() {
    if (fetching) {
      dirty = true;
      return;
    }
    fetching = true;
    try {
      do {
        dirty = false;
        const result = await invoke<State>('state');
        if (alive) {
          workspace = result;
          noteRevision(result.document);
          const title = result.document
            ? `${result.document.name} · ${label(result.document.target)} — Oryc`
            : 'Oryc';
          if (title !== lastTitle) {
            await getCurrentWindow().setTitle(title);
            lastTitle = title;
          }
        }
      } while (dirty && alive);
    } catch (e) {
      fail(String(e));
    } finally {
      fetching = false;
    }
  }
  async function open(target: Target) {
    error = '';
    try {
      await reader?.save();
      await invoke('open_document', { target });
      await refresh();
    } catch (e) {
      fail(String(e));
    }
  }
  async function openRecent(id: string) {
    error = '';
    try {
      await reader?.save();
      await invoke('open_recent', { id });
      await refresh();
    } catch (e) {
      fail(String(e));
      await refresh();
    }
  }
  async function local() {
    try {
      const path = await invoke<string | null>('choose_local');
      if (path) await open({ kind: 'local', path });
    } catch (e) {
      fail(String(e));
    }
  }
  async function home() {
    if (!document) return;
    await reader?.save();
    await invoke('close_document', { id: document.id });
    await refresh();
  }
  function showConnection() {
    connectionOwner = crypto.randomUUID();
    connection = true;
  }
  function openSettings() {
    draft = { ...workspace.settings };
    settingsOpen = true;
  }
  const footer = provideFooter();
  provideAppActions({
    home: () => void home(),
    openFile: () => void local(),
    openRemote: showConnection,
    openSettings,
    get updated() {
      return updated;
    },
  });
  function label(target: Target) {
    return target.kind === 'local' ? 'Local' : target.host;
  }
  onMount(async () => {
    let revealed = false;
    const reveal = async () => {
      if (revealed) return;
      revealed = true;
      try {
        await revealWindow();
      } catch {
        // Rust falls back to showing the window if IPC fails.
      }
    };
    try {
      // A plain `listen` would also get events aimed at other windows.
      const self = getCurrentWebviewWindow();
      unlisten.push(await self.listen('state-changed', () => void refresh()));
      unlisten.push(
        await self.listen<string>('menu-action', ({ payload }) => {
          switch (payload) {
            case 'open-file':
              void local();
              break;
            case 'open-remote':
              showConnection();
              break;
            case 'preferences':
              openSettings();
              break;
            case 'close-document':
              if (document) void home();
              else void getCurrentWindow().close();
              break;
            case 'print':
              reader?.print();
              break;
            case 'export-pdf':
              reader?.exportPdf();
              break;
          }
        }),
      );
      unlisten.push(
        await getCurrentWindow().onCloseRequested(async (event) => {
          if (closing) return;
          event.preventDefault();
          closing = true;
          await reader?.save();
          await getCurrentWindow().destroy();
        }),
      );
      unlisten.push(
        await getCurrentWindow().onFocusChanged((event) => {
          if (event.payload) void refresh();
        }),
      );
      unlisten.push(
        await getCurrentWebview().onDragDropEvent((event) => {
          if (event.payload.type === 'drop' && event.payload.paths[0])
            void open({ kind: 'local', path: event.payload.paths[0] });
        }),
      );
      await refresh();
      void invoke<string>('app_version')
        .then((version) => {
          if (alive) appVersion = version;
        })
        .catch(() => {});
      ready = true;
      await reveal();
      const plan = await invoke<import('./lib/verification').Plan | null>(
        'test_plan',
      );
      if (plan) {
        const { verify } = await import('./lib/verification');
        void verify(plan);
      }
    } catch (e) {
      fail(String(e));
      await reveal();
    }
  });
  onDestroy(() => {
    alive = false;
    clearTimeout(updatedTimer);
    unlisten.forEach((fn) => fn());
  });
  function keyboard(event: KeyboardEvent) {
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'o'
    ) {
      event.preventDefault();
      void local();
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'w' &&
      document
    ) {
      event.preventDefault();
      void home();
    }
    if (event.key === 'Escape' && !workspace.challenges.length) {
      connection = false;
      settingsOpen = false;
      error = '';
    }
  }
  async function setPageColors(pageColors: PageColors) {
    // Applied here first so the page does not wait for the file to be written.
    workspace.settings.page_colors = pageColors;
    try {
      await invoke('set_page_colors', { pageColors });
    } catch (e) {
      fail(String(e));
      await refresh();
    }
  }
  async function saveSettings() {
    try {
      await invoke('update_settings', { settings: draft });
      settingsOpen = false;
      await refresh();
    } catch (e) {
      fail(String(e));
    }
  }
</script>

<svelte:window onkeydown={keyboard} />
<div
  class="app"
  class:image-fullscreen={imageFullscreen}
  class:light={workspace.settings.theme === 'light'}
  class:follow-system={workspace.settings.theme === 'system'}
>
  {#if !document}<nav class="toolbar home-bar" aria-label="Window actions">
      <AppMenu /><Wordmark />
    </nav>{/if}
  {#if workspace.warning}<div class="warning-banner">
      {workspace.warning}
    </div>{/if}
  {#if error}<div class="error-banner" role="alert">
      <span>{error}</span><button
        onclick={() => (error = '')}
        aria-label="Dismiss error">×</button
      >
    </div>{/if}
  {#if document}
    <DocumentViewer
      doc={document}
      pageColors={workspace.settings.page_colors}
      recolorPages={workspace.recolor_pages}
      onpagecolors={setPageColors}
      fullscreen={imageFullscreen}
      onfullscreen={setImageFullscreen}
      onerror={readerFailure}
      onbusy={readerBusy}
      bind:this={reader}
    />
    {#if !imageFullscreen}{#key document.id}<StatusBar
          doc={document}
          tools={footer.content}
          challenges={workspace.challenges}
          rendering={readerFeedback.id === document.id &&
            readerFeedback.rendering}
          renderError={readerFeedback.id === document.id
            ? readerFeedback.error
            : ''}
          errorLine={readerFeedback.line}
          onretry={() => void invoke('retry', { id: document!.id }).catch(fail)}
          onbrowse={showConnection}
        />{/key}{/if}
  {:else}
    <main class="home">
      <section class="home-intro">
        <div class="home-mark"><Mark height={260} detailed /></div>
        <h1>You and your agent,<br />on the same page.</h1>
        <p class="intro-copy">
          Open a PDF, image or Markdown file and comment on what you want
          changed. Ask your agent to address your comments, and the page updates
          here.
        </p>
      </section>
      <div class="open-actions">
        <button class="open-card" onclick={() => void local()}
          ><svg
            viewBox="0 0 24 24"
            width="26"
            height="26"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            aria-hidden="true"><path d="M5 3h9l5 5v13H5zM14 3v5h5" /></svg
          ><span class="open-card-text"
            ><strong>Open file</strong><span
              >Choose a PDF, image, or Markdown file</span
            ></span
          ><kbd>{modBadge('O')}</kbd></button
        >
        <button class="open-card" onclick={showConnection}
          ><svg
            viewBox="0 0 24 24"
            width="26"
            height="26"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            aria-hidden="true"><path d="m4 5 7 7-7 7M12 19h8" /></svg
          ><span class="open-card-text"
            ><strong>Open from SSH</strong><span
              >Connect, browse, and watch remotely</span
            ></span
          ></button
        >
      </div>
      <section class="recents">
        <div class="section-heading">
          <h2>Recent files</h2>
          {#if workspace.recents.length}<button
              class="text-button"
              onclick={() => void invoke('remove_recent', { id: null })}
              >Clear recents</button
            >{/if}
        </div>
        {#if workspace.recents.length}<div class="recent-list">
            {#each workspace.recents as recent (recent.id)}<div
                class="recent-row"
              >
                <button
                  class="recent-open"
                  onclick={() => void openRecent(recent.id)}
                  ><img
                    class="recent-icon"
                    src={recentIcon(recent.name)}
                    alt=""
                    width="24"
                    height="24"
                  /><span class="recent-info"
                    ><strong>{recent.name}</strong><span
                      title={recent.target.path}>{recent.target.path}</span
                    ></span
                  ><span class="recent-source">{label(recent.target)}</span
                  ><span class="recent-date"
                    >{new Date(recent.opened * 1000).toLocaleDateString()}</span
                  ></button
                ><button
                  class="recent-remove"
                  onclick={() =>
                    void invoke('remove_recent', { id: recent.id })}
                  aria-label={`Remove ${recent.name} from recents`}>×</button
                >
              </div>{/each}
          </div>
        {:else}<div class="recent-empty">
            <Mark height={34} />
            <p>
              {ready
                ? 'Your next read starts here.'
                : 'Loading your workspace…'}
            </p>
            <small
              >Documents you open will appear here with their reading position.</small
            >
          </div>{/if}
      </section>
      <div class="cli-hint">
        <span class="muted">From your terminal</span><code
          >oryc devbox:/home/alice/paper/main.pdf</code
        >
      </div>
      <p class="privacy-note">
        Read-only SSH access · Credentials never saved · No cloud account{#if appVersion}
          · v{appVersion}{/if}
      </p>
    </main>
  {/if}
  {#if connection}<Connection
      owner={connectionOwner}
      onclose={() => (connection = false)}
      onopened={() => {
        connection = false;
        void refresh();
      }}
    />{/if}
  {#if settingsOpen}<div class="modal-backdrop">
      <div
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        tabindex="-1"
      >
        <header>
          <div>
            <p class="eyebrow">MAKE YOURSELF AT HOME</p>
            <h2 id="settings-title">Preferences</h2>
          </div>
          <button
            onclick={() => (settingsOpen = false)}
            aria-label="Close settings">×</button
          >
        </header>
        <form
          class="form-stack"
          onsubmit={(e) => {
            e.preventDefault();
            void saveSettings();
          }}
        >
          <label
            >App theme<select bind:value={draft.theme}
              ><option value="dark">Dark</option><option value="light"
                >Light</option
              ><option value="system">Follow system</option></select
            ></label
          >
          <div class="form-row">
            <label
              >Metadata polling (ms)<input
                type="number"
                min="500"
                max="10000"
                step="100"
                bind:value={draft.poll_ms}
              /></label
            ><label
              >Forced verification (ms)<input
                type="number"
                min="5000"
                max="300000"
                step="1000"
                bind:value={draft.verify_ms}
              /></label
            >
          </div>
          <p class="muted small">
            Periodic content checks detect rebuilds that keep the same file size
            and timestamp. More frequent checks use more bandwidth.
          </p>
          <label
            >Maximum file size (MiB)<input
              type="number"
              min="1"
              max="2048"
              bind:value={draft.max_mb}
            /></label
          >
          <footer>
            {#if appVersion}<span class="dialog-version">Oryc {appVersion}</span
              >{/if}
            <button type="button" onclick={() => (settingsOpen = false)}
              >Cancel</button
            ><button class="primary" type="submit">Save preferences</button>
          </footer>
        </form>
      </div>
    </div>{/if}
  {#if workspace.challenges.length}{#key workspace.challenges[0].id}<Authentication
        challenge={workspace.challenges[0]}
        onerror={fail}
      />{/key}{/if}
</div>

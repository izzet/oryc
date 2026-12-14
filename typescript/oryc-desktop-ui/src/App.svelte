<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import pdfIcon from '../../../rust/oryc-desktop/icons/pdf.ico?url';
  import markdownIcon from '../../../rust/oryc-desktop/icons/markdown.ico?url';
  import imageIcon from '../../../rust/oryc-desktop/icons/image.ico?url';
  import DocumentViewer from './features/document/DocumentViewer.svelte';
  import StatusBar from './features/reader/StatusBar.svelte';
  import Connection from './features/connection/Connection.svelte';
  import Authentication from './features/connection/Authentication.svelte';
  import type { State, Target, Settings } from './lib/types';

  function recentIcon(name: string) {
    if (/\.(?:md|markdown)$/i.test(name)) return markdownIcon;
    if (/\.(?:png|jpe?g|webp)$/i.test(name)) return imageIcon;
    return pdfIcon;
  }

  let workspace = $state<State>({
    document: null,
    challenges: [],
    recents: [],
    settings: { poll_ms: 1000, verify_ms: 15000, max_mb: 250, theme: 'dark' },
    warning: null,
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
  let readerFeedback = $state({ id: '', rendering: false, error: '' });
  function readerBusy(id: string, rendering: boolean) {
    if (id === document?.id)
      readerFeedback = {
        id,
        rendering,
        error: readerFeedback.id === id ? readerFeedback.error : '',
      };
  }
  function readerFailure(id: string, message: string) {
    if (id === document?.id)
      readerFeedback = {
        id,
        error: message,
        rendering: readerFeedback.id === id && readerFeedback.rendering,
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
      unlisten.push(await listen('state-changed', () => void refresh()));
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
    unlisten.forEach((fn) => fn());
  });
  function keyboard(event: KeyboardEvent) {
    if (event.ctrlKey && event.key === 'o') {
      event.preventDefault();
      void local();
    }
    if (event.ctrlKey && event.key === 'w' && document) {
      event.preventDefault();
      void home();
    }
    if (event.key === 'Escape' && !workspace.challenges.length) {
      connection = false;
      settingsOpen = false;
      error = '';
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
  <nav class="window-header" aria-label="Window actions">
    <button
      class="brand"
      onclick={() => void home()}
      title="Close document and return Home">⇄ <span>Oryc</span></button
    >
    <div class="window-document">
      {document?.name ?? 'Your reading workspace'}
    </div>
    <button onclick={() => void local()} title="Open a local file (Ctrl+O)"
      >Open file</button
    >
    <button onclick={showConnection}>Open from SSH</button>
    <button
      class="settings-button"
      onclick={() => {
        draft = { ...workspace.settings };
        settingsOpen = true;
      }}
      title="Settings"
      aria-label="Settings">⚙</button
    >
  </nav>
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
      fullscreen={imageFullscreen}
      onfullscreen={setImageFullscreen}
      onerror={readerFailure}
      onbusy={readerBusy}
      bind:this={reader}
    />
    {#if !imageFullscreen}{#key document.id}<StatusBar
          doc={document}
          challenges={workspace.challenges}
          rendering={readerFeedback.id === document.id &&
            readerFeedback.rendering}
          renderError={readerFeedback.id === document.id
            ? readerFeedback.error
            : ''}
          onretry={() => void invoke('retry', { id: document!.id }).catch(fail)}
          onbrowse={showConnection}
        />{/key}{/if}
  {:else}
    <main class="home">
      <div class="home-topline">
        <span class="wordmark">Oryc<span class="version">PREVIEW</span></span
        ><span class="muted small"
          >Local files. Remote machines. One reader.</span
        >
      </div>
      <section class="home-intro">
        <p class="eyebrow">YOUR DOCUMENTS, WITHIN REACH</p>
        <h1>Open files.<br /><span>Follow your changes.</span></h1>
        <p class="intro-copy">
          Preview a PDF, image, or Markdown file from this computer or over SSH.
          Oryc refreshes the preview when the file changes.
        </p>
      </section>
      <div class="open-actions">
        <button class="open-card" onclick={() => void local()}
          ><span class="action-icon">▤</span><strong>Open file</strong><span
            >Choose a PDF, image, or Markdown file</span
          ><kbd>Ctrl O</kbd></button
        >
        <button class="open-card remote" onclick={showConnection}
          ><span class="action-icon">⇄</span><strong>Open from SSH</strong><span
            >Connect, browse, and watch remotely</span
          ><span class="action-arrow">↗</span></button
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
            <span>▤</span>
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
          >oryc iit-ares:/home/iyildirim/paper/main.pdf</code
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

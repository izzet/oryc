<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Reader from './features/reader/Reader.svelte';
  import Connection from './features/connection/Connection.svelte';
  import Authentication from './features/connection/Authentication.svelte';
  import type { State, Target, Settings } from './lib/types';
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
    ready = $state(false);
  let draft = $state<Settings>({
    poll_ms: 1000,
    verify_ms: 15000,
    max_mb: 250,
    theme: 'dark',
  });
  let reader = $state<Reader>();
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
            ? `${result.document.name} · ${label(result.document.target)} — SSHPDF`
            : 'SSHPDF';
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
  function statusText(status: string) {
    return (
      (
        {
          opening: 'Opening',
          connecting: 'Connecting',
          ready: 'Update ready',
          watching: 'Watching',
          downloading: 'Downloading update',
          reconnecting: 'Reconnecting',
          disconnected: 'Disconnected',
          error: 'Invalid update',
        } as Record<string, string>
      )[status] ?? status
    );
  }
  onMount(async () => {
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
        await getCurrentWindow().onFocusChanged(() => void refresh()),
      );
      unlisten.push(
        await getCurrentWebview().onDragDropEvent((event) => {
          if (event.payload.type === 'drop' && event.payload.paths[0])
            void open({ kind: 'local', path: event.payload.paths[0] });
        }),
      );
      await refresh();
      ready = true;
      const plan = await invoke<import('./lib/verification').Plan | null>(
        'test_plan',
      );
      if (plan) {
        const { verify } = await import('./lib/verification');
        void verify(plan);
      }
    } catch (e) {
      fail(String(e));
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
  class:light={workspace.settings.theme === 'light'}
  class:follow-system={workspace.settings.theme === 'system'}
>
  <nav class="window-header" aria-label="Window actions">
    <button
      class="brand"
      onclick={() => void home()}
      title="Close document and return Home">⇄ <span>SSHPDF</span></button
    >
    <div class="window-document">
      {document?.name ?? 'Your reading workspace'}
    </div>
    <button onclick={() => void local()} title="Open a local PDF (Ctrl+O)"
      >Open PDF</button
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
    <Reader doc={document} onerror={fail} bind:this={reader} />
    <footer class="status-bar">
      <span class="source-chip"
        >{document.target.kind === 'remote' ? 'SSH' : 'LOCAL'}</span
      ><span class="document-path" title={document.target.path}
        >{label(document.target)} · {document.target.path}</span
      >
      <div class="toolbar-spacer"></div>
      <span
        class="status-indicator"
        class:warning={['error', 'disconnected', 'reconnecting'].includes(
          document.status,
        )}
      ></span><span title={document.detail}>{statusText(document.status)}</span
      ><button
        onclick={() => void invoke('retry', { id: document!.id })}
        title="Check for updates or reconnect">↻</button
      >
    </footer>
    {#if document.detail && ['error', 'disconnected', 'reconnecting'].includes(document.status)}<div
        class="recovery-panel"
      >
        <span>{document.detail}</span><button
          onclick={() => void invoke('retry', { id: document!.id })}
          >Retry</button
        ><button onclick={showConnection}>Browse SSH…</button>
      </div>{/if}
  {:else}
    <main class="home">
      <div class="home-topline">
        <span class="wordmark">SSHPDF<span class="version">PREVIEW</span></span
        ><span class="muted small"
          >Local files. Remote machines. One reader.</span
        >
      </div>
      <section class="home-intro">
        <p class="eyebrow">YOUR DOCUMENTS, WITHIN REACH</p>
        <h1>Keep reading.<br /><span>Let the PDF keep up.</span></h1>
        <p class="intro-copy">
          Open a paper here or over SSH. Read comfortably while every rebuild
          finds its way to your preview.
        </p>
      </section>
      <div class="open-actions">
        <button class="open-card" onclick={() => void local()}
          ><span class="action-icon">▤</span><strong>Open PDF</strong><span
            >Choose a document on this computer</span
          ><kbd>Ctrl O</kbd></button
        >
        <button class="open-card remote" onclick={showConnection}
          ><span class="action-icon">⇄</span><strong>Open PDF from SSH</strong
          ><span>Connect, browse, and watch remotely</span><span
            class="action-arrow">↗</span
          ></button
        >
      </div>
      <section class="recents">
        <div class="section-heading">
          <h2>Recent documents</h2>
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
                  onclick={() => void open(recent.target)}
                  ><span class="recent-icon">▤</span><span class="recent-info"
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
          >sshpdf iit-ares:/home/iyildirim/paper/main.pdf</code
        >
      </div>
      <p class="privacy-note">
        Read-only SSH access · Credentials never saved · No cloud account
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
            >Maximum PDF size (MiB)<input
              type="number"
              min="1"
              max="2048"
              bind:value={draft.max_mb}
            /></label
          >
          <footer>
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

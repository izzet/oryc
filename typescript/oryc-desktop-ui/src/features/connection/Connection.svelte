<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import type { Browser, Entry, Target } from '../../lib/types';
  let {
    onclose,
    onopened,
    owner,
  }: { onclose: () => void; onopened: () => void; owner: string } = $props();
  let hosts = $state<string[]>([]),
    host = $state(''),
    user = $state(''),
    port = $state('22'),
    custom = $state(false),
    busy = $state(false),
    error = $state('');
  let browser = $state<Browser | null>(null),
    entries = $state<Entry[]>([]),
    path = $state(''),
    selected = $state(''),
    all = $state(false);
  let alive = true;
  let listing = 0;
  onMount(async () => {
    try {
      hosts = await invoke<string[]>('list_hosts');
      if (hosts.length) host = hosts[0];
      else custom = true;
    } catch (e) {
      error = String(e);
      custom = true;
    }
  });
  onDestroy(() => {
    alive = false;
    void invoke('cancel_operation', { id: owner });
  });
  async function connect() {
    error = '';
    busy = true;
    try {
      const target: Target = {
        kind: 'remote',
        host,
        path: '/',
        user: custom ? user || null : null,
        port: custom ? Number(port) : null,
      };
      const result = await invoke<Browser>('connect_browser', {
        id: owner,
        target,
      });
      if (!alive) return;
      browser = result;
      path = result.path;
      await list(path);
    } catch (e) {
      if (alive) error = String(e);
    } finally {
      if (alive) busy = false;
    }
  }
  async function list(directory: string) {
    if (!browser) return;
    const seq = ++listing;
    busy = true;
    error = '';
    selected = '';
    try {
      const rows = await invoke<Entry[]>('list_directory', {
        id: browser.id,
        path: directory,
      });
      if (alive && seq === listing) {
        entries = rows;
        path = directory;
      }
    } catch (e) {
      if (alive && seq === listing) error = String(e);
    } finally {
      if (alive && seq === listing) busy = false;
    }
  }
  async function open(file: string) {
    if (!browser || !file) return;
    busy = true;
    error = '';
    try {
      await invoke('open_browsed', { id: browser.id, path: file });
      onopened();
    } catch (e) {
      error = String(e);
      busy = false;
    }
  }
  function parent() {
    const parts = path.replace(/\/$/, '').split('/');
    parts.pop();
    void list(parts.join('/') || '/');
  }
</script>

<div class="modal-backdrop">
  <div
    class="dialog connection"
    role="dialog"
    aria-modal="true"
    aria-labelledby="connection-title"
    tabindex="-1"
  >
    <header>
      <div>
        <p class="eyebrow">READ OVER SSH</p>
        <h2 id="connection-title">
          {browser ? 'Choose a document' : 'Connect to a machine'}
        </h2>
      </div>
      <button
        class="icon-button"
        onclick={onclose}
        aria-label="Cancel connection">×</button
      >
    </header>
    {#if !browser}
      <p class="muted">
        Use an SSH profile or enter a direct connection. Your credentials stay
        in memory.
      </p>
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void connect();
        }}
        class="form-stack"
      >
        <label
          >Connection<select
            disabled={busy}
            value={custom ? 'custom' : host}
            onchange={(e) => {
              custom = e.currentTarget.value === 'custom';
              host = custom ? '' : e.currentTarget.value;
            }}
            >{#each hosts as alias (alias)}<option value={alias}>{alias}</option
              >{/each}<option value="custom">Add custom host…</option></select
          ></label
        >
        {#if custom}<label
            >Hostname<input
              bind:value={host}
              required
              placeholder="server.example.edu"
              disabled={busy}
            /></label
          >
          <div class="form-row">
            <label
              >Username<input
                bind:value={user}
                required
                placeholder="alice"
                disabled={busy}
              /></label
            ><label
              >Port<input
                bind:value={port}
                type="number"
                min="1"
                max="65535"
                required
                disabled={busy}
              /></label
            >
          </div>{/if}
        {#if error}<div class="inline-error" role="alert">{error}</div>{/if}
        <footer>
          <button type="button" onclick={onclose}>Cancel</button><button
            class="primary"
            disabled={busy || !host}
            type="submit">{busy ? 'Connecting…' : 'Connect →'}</button
          >
        </footer>
      </form>
    {:else}
      <p class="muted">
        {browser.host} <span class="secure-label">SFTP · read only</span>
      </p>
      <form
        class="path-bar"
        onsubmit={(e) => {
          e.preventDefault();
          void list(path);
        }}
      >
        <button
          type="button"
          onclick={parent}
          disabled={busy || path === '/'}
          title="Parent folder">↑</button
        ><input
          aria-label="Remote absolute directory or file path"
          bind:value={path}
        /><button disabled={busy} type="submit">Go</button><button
          type="button"
          disabled={busy}
          onclick={() => void list(path)}>↻</button
        >
      </form>
      <div class="browser-controls">
        <label class="checkbox-label"
          ><input type="checkbox" bind:checked={all} /> Show all files</label
        ><span class="muted">Double-click to open</span>
      </div>
      <div class="file-list" aria-busy={busy}>
        {#each entries.filter((e) => e.directory || all || /\.(?:pdf|png|jpe?g|webp|svg|mmd|mermaid|md|markdown)$/i.test(e.name)) as entry (entry.path)}
          <button
            class:selected={selected === entry.path}
            onclick={() => (selected = entry.path)}
            ondblclick={() =>
              entry.directory ? void list(entry.path) : void open(entry.path)}
            ><span class="file-icon">{entry.directory ? '▰' : '▤'}</span><span
              >{entry.name}</span
            ><small
              >{entry.directory
                ? 'Folder'
                : entry.size
                  ? `${Math.ceil(entry.size / 1024)} KB`
                  : 'File'}</small
            ></button
          >
        {/each}
        {#if !entries.length && !busy}<p class="empty-note">
            This folder is empty.
          </p>{/if}
        {#if busy}<p class="empty-note">Loading…</p>{/if}
      </div>
      {#if error}<div class="inline-error" role="alert">{error}</div>{/if}
      <footer>
        <button onclick={onclose}>Cancel</button><button
          disabled={busy}
          onclick={() => void open(path)}>Open path directly</button
        ><button
          class="primary"
          disabled={busy || !selected}
          onclick={() => {
            const entry = entries.find((e) => e.path === selected);
            if (entry?.directory) void list(selected);
            else void open(selected);
          }}>Open selected →</button
        >
      </footer>
    {/if}
  </div>
</div>

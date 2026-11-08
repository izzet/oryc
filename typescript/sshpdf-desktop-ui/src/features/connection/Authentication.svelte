<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import type { Challenge } from '../../lib/types';
  let {
    challenge,
    onerror,
  }: { challenge: Challenge; onerror: (e: string) => void } = $props();
  let values = $state<string[]>([]),
    busy = $state(false);
  let dialog: HTMLDivElement;
  onMount(() => {
    dialog.querySelector<HTMLInputElement>('input')?.focus();
  });
  async function respond(answer: string[] | null) {
    busy = true;
    try {
      await invoke('respond_auth', { id: challenge.id, values: answer });
      values = [];
    } catch (e) {
      onerror(String(e));
    } finally {
      busy = false;
    }
  }
</script>

<div class="modal-backdrop auth-backdrop">
  <div
    class="dialog auth-dialog"
    bind:this={dialog}
    role="dialog"
    aria-modal="true"
    aria-labelledby="auth-title"
    tabindex="-1"
  >
    <p class="eyebrow">
      {challenge.kind === 'trust'
        ? 'VERIFY SERVER IDENTITY'
        : 'SECURE CONNECTION'}
    </p>
    <h2 id="auth-title">{challenge.title}</h2>
    <p class="challenge-detail">{challenge.detail}</p>
    {#if challenge.kind === 'trust'}
      <p class="muted">
        Only continue if this fingerprint matches the server you intend to
        reach. A changed trusted key is always blocked.
      </p>
      <footer>
        <button disabled={busy} onclick={() => void respond(null)}
          >Cancel</button
        ><button disabled={busy} onclick={() => void respond(['once'])}
          >Trust once</button
        ><button
          class="primary"
          disabled={busy}
          onclick={() => void respond(['save'])}>Trust and remember</button
        >
      </footer>
    {:else}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void respond(challenge.prompts.map((_, i) => values[i] ?? ''));
        }}
        class="form-stack"
      >
        {#each challenge.prompts as prompt, index (index)}<label
            >{prompt.label}<input
              type={prompt.echo ? 'text' : 'password'}
              bind:value={values[index]}
              autocomplete="off"
              spellcheck="false"
              required
              disabled={busy}
            /></label
          >{/each}
        <p class="muted small">Credentials are not saved.</p>
        <footer>
          <button
            type="button"
            disabled={busy}
            onclick={() => void respond(null)}>Cancel</button
          ><button class="primary" disabled={busy} type="submit"
            >Continue →</button
          >
        </footer>
      </form>
    {/if}
  </div>
</div>

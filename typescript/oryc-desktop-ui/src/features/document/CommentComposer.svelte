<script lang="ts">
  import { onMount } from 'svelte';
  import type { CommentDraft } from '../../lib/comments';
  import { modShortcut } from '../../lib/platform';

  let {
    draft,
    submitting,
    error,
    onsubmit,
    oncancel,
  }: {
    draft: CommentDraft;
    submitting: boolean;
    error: string;
    onsubmit: (body: string) => void | Promise<void>;
    oncancel: () => void;
  } = $props();

  let body = $state('');
  let textarea = $state<HTMLTextAreaElement>();

  onMount(() => {
    textarea?.focus();
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      oncancel();
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault();
      submit();
    }
  }

  function submit() {
    const trimmed = body.trim();
    if (!trimmed || submitting) return;
    void onsubmit(trimmed);
  }
</script>

<div class="comment-composer-backdrop" role="dialog" aria-label="New comment">
  <form
    class="comment-composer"
    onsubmit={(event) => {
      event.preventDefault();
      submit();
    }}
  >
    <div class="comment-composer-header">
      <strong>New comment</strong>
      <button
        type="button"
        class="comment-icon-btn"
        onclick={oncancel}
        aria-label="Close comment composer"
        disabled={submitting}>×</button
      >
    </div>
    <div class="comment-anchor-chip">{draft.summary}</div>
    {#if draft.preview}
      <blockquote class="comment-quote-preview">{draft.preview}</blockquote>
    {/if}
    <textarea
      bind:this={textarea}
      bind:value={body}
      rows="4"
      placeholder="Write feedback or a question for your agent…"
      disabled={submitting}
      onkeydown={handleKeydown}></textarea>
    {#if error}
      <p class="comment-error" role="alert">{error}</p>
    {/if}
    <div class="comment-composer-actions">
      <span class="muted small">{modShortcut('Enter')} to post</span>
      <button type="button" onclick={oncancel} disabled={submitting}
        >Cancel</button
      >
      <button
        type="submit"
        class="comment-primary-btn"
        disabled={submitting || !body.trim()}
      >
        {submitting ? 'Posting…' : 'Post comment'}
      </button>
    </div>
  </form>
</div>

<script lang="ts">
  import SidePanel from '../shell/SidePanel.svelte';
  import { untrack } from 'svelte';
  import type { Comment, CommentStatus } from '../../lib/types';
  import {
    commentDraftPreview,
    formatCommentTime,
    movedQuotes,
    placedSummary,
  } from '../../lib/comments';
  import type { Placement } from '../../lib/pdf/anchor';

  let {
    comments,
    placements,
    selectedId,
    busyId,
    onclose,
    onselect,
    onreply,
    onsetstatus,
    ondelete,
  }: {
    comments: Comment[];
    placements: Record<string, Placement>;
    selectedId: string | null;
    busyId: string | null;
    onclose: () => void;
    onselect: (comment: Comment) => void;
    onreply: (commentId: string, body: string) => Promise<void>;
    onsetstatus: (commentId: string, status: CommentStatus) => Promise<void>;
    ondelete: (commentId: string) => Promise<void>;
  } = $props();

  let tab = $state<CommentStatus>('open');
  let replyingTo = $state<string | null>(null);
  let replyDraft = $state('');
  let actionError = $state('');

  let openComments = $derived(comments.filter((c) => c.status === 'open'));
  let resolvedComments = $derived(
    comments.filter((c) => c.status === 'resolved'),
  );
  let visibleComments = $derived(
    tab === 'open' ? openComments : resolvedComments,
  );

  $effect(() => {
    const id = selectedId;
    if (!id) return;
    const match = untrack(() => comments.find((c) => c.id === id));
    if (match && match.status !== untrack(() => tab)) {
      tab = match.status;
    }
    requestAnimationFrame(() => {
      document
        .querySelector<HTMLElement>(`[data-comment-card="${CSS.escape(id)}"]`)
        ?.scrollIntoView({ block: 'nearest' });
    });
  });

  async function submitReply(commentId: string) {
    const text = replyDraft.trim();
    if (!text) return;
    actionError = '';
    try {
      await onreply(commentId, text);
      replyDraft = '';
      replyingTo = null;
    } catch (error) {
      actionError = String(error);
    }
  }

  async function toggleStatus(comment: Comment) {
    actionError = '';
    const next: CommentStatus = comment.status === 'open' ? 'resolved' : 'open';
    try {
      await onsetstatus(comment.id, next);
    } catch (error) {
      actionError = String(error);
    }
  }

  async function remove(commentId: string) {
    actionError = '';
    try {
      await ondelete(commentId);
      if (replyingTo === commentId) {
        replyingTo = null;
        replyDraft = '';
      }
    } catch (error) {
      actionError = String(error);
    }
  }
</script>

{#snippet tabs()}
  <div class="comments-tabs" role="tablist" aria-label="Comment filter">
    <button
      role="tab"
      aria-selected={tab === 'open'}
      class:pressed={tab === 'open'}
      onclick={() => (tab = 'open')}
    >
      Open ({openComments.length})
    </button>
    <button
      role="tab"
      aria-selected={tab === 'resolved'}
      class:pressed={tab === 'resolved'}
      onclick={() => (tab = 'resolved')}
    >
      Resolved ({resolvedComments.length})
    </button>
  </div>
{/snippet}

<SidePanel
  name="comments-panel"
  side="right"
  label="Comments"
  heading={tabs}
  closeLabel="Close comments panel"
  {onclose}
>
  {#if actionError}
    <p class="comment-error comments-panel-error" role="alert">
      {actionError}
    </p>
  {/if}

  <div class="comments-list">
    {#if !visibleComments.length}
      <div class="comments-empty">
        <p>
          {tab === 'open' ? 'No open comments.' : 'No resolved comments.'}
        </p>
        <small>
          Select text or drag a region on the document to start a thread.
        </small>
      </div>
    {:else}
      {#each visibleComments as comment (comment.id)}
        {@const quotePreview = commentDraftPreview(comment.anchor)}
        {@const placed = placedSummary(comment.anchor, placements[comment.id])}
        {@const quotes = movedQuotes(comment)}
        <article
          class="comment-card"
          class:selected={selectedId === comment.id}
          class:resolved={comment.status === 'resolved'}
          data-comment-card={comment.id}
        >
          <button
            type="button"
            class="comment-card-jump"
            onclick={() => onselect(comment)}
          >
            <div class="comment-card-meta">
              <span class="comment-id-badge">{comment.id}</span>
              <span
                class="comment-author-tag"
                class:agent={comment.author === 'agent'}
              >
                {comment.author === 'agent' ? 'Agent' : 'You'}
              </span>
              <span class="muted small"
                >{formatCommentTime(comment.created_at)}</span
              >
              {#if comment.moved}
                <span class="comment-moved-tag"
                  >Moved by {comment.moved.by === 'agent'
                    ? 'agent'
                    : 'you'}</span
                >
              {/if}
              {#if placed.warning}
                <span class="comment-warning-tag">{placed.warning}</span>
              {/if}
            </div>
            <div class="comment-anchor-chip">
              {placed.summary}
            </div>
            {#if quotes}
              <blockquote class="comment-quote-preview">
                <div><b>was</b> <s>{quotes.was}</s></div>
                {#if quotes.now}<div><b>now</b> {quotes.now}</div>{/if}
              </blockquote>
            {:else if quotePreview}
              <blockquote class="comment-quote-preview">
                {quotePreview}
              </blockquote>
            {/if}
            <p class="comment-body">{comment.body}</p>
          </button>

          {#if comment.replies?.length}
            <div class="comment-replies">
              {#each comment.replies as reply (reply.id)}
                <div class="comment-reply">
                  <div class="comment-card-meta">
                    <span
                      class="comment-author-tag"
                      class:agent={reply.author === 'agent'}
                    >
                      {reply.author === 'agent' ? 'Agent' : 'You'}
                    </span>
                    <span class="muted small"
                      >{formatCommentTime(reply.created_at)}</span
                    >
                  </div>
                  <p class="comment-body">{reply.body}</p>
                </div>
              {/each}
            </div>
          {/if}

          <div class="comment-card-actions">
            <button
              type="button"
              disabled={busyId === comment.id}
              onclick={() => {
                if (replyingTo === comment.id) {
                  replyingTo = null;
                } else {
                  replyingTo = comment.id;
                  replyDraft = '';
                }
              }}>Reply</button
            >
            <button
              type="button"
              disabled={busyId === comment.id}
              onclick={() => void toggleStatus(comment)}
            >
              {comment.status === 'open' ? 'Resolve' : 'Reopen'}
            </button>
            <button
              type="button"
              disabled={busyId === comment.id}
              onclick={() => void remove(comment.id)}>Delete</button
            >
          </div>

          {#if replyingTo === comment.id}
            <form
              class="comment-reply-form"
              onsubmit={(event) => {
                event.preventDefault();
                void submitReply(comment.id);
              }}
            >
              <textarea
                bind:value={replyDraft}
                rows="2"
                placeholder="Write a reply…"
                disabled={busyId === comment.id}
                onkeydown={(event) => {
                  if (event.key === 'Escape') {
                    event.stopPropagation();
                    replyingTo = null;
                  } else if (
                    (event.ctrlKey || event.metaKey) &&
                    event.key === 'Enter'
                  ) {
                    event.preventDefault();
                    void submitReply(comment.id);
                  }
                }}></textarea>
              <div class="comment-reply-actions">
                <button
                  type="button"
                  disabled={busyId === comment.id}
                  onclick={() => (replyingTo = null)}>Cancel</button
                >
                <button
                  type="submit"
                  class="comment-primary-btn"
                  disabled={busyId === comment.id || !replyDraft.trim()}
                >
                  Reply
                </button>
              </div>
            </form>
          {/if}
        </article>
      {/each}
    {/if}
  </div>
</SidePanel>

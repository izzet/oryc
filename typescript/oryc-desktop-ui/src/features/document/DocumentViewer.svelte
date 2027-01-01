<script lang="ts">
  import { untrack } from 'svelte';
  import type {
    Comment,
    CommentAnchor,
    CommentStatus,
    DocumentInfo,
    PageColors,
  } from '../../lib/types';
  import { invoke } from '@tauri-apps/api/core';
  import {
    addComment,
    deleteComment,
    focusComment,
    moveComment,
    replyComment,
    setCommentStatus,
    type CommentDraft,
  } from '../../lib/comments';
  import Reader from '../reader/Reader.svelte';
  import ImageViewer from '../image/ImageViewer.svelte';
  import MarkdownViewer from '../markdown/MarkdownViewer.svelte';
  import CommentsPanel from './CommentsPanel.svelte';
  import CommentComposer from './CommentComposer.svelte';
  import type { Placement } from '../../lib/pdf/anchor';

  let {
    doc,
    pageColors,
    recolorPages,
    onpagecolors,
    fullscreen,
    onfullscreen,
    onerror,
    onbusy,
  }: {
    doc: DocumentInfo;
    pageColors: PageColors;
    recolorPages: boolean;
    onpagecolors: (value: PageColors) => void;
    fullscreen: boolean;
    onfullscreen: (value: boolean) => Promise<void>;
    onerror: (id: string, message: string, line?: number) => void;
    onbusy: (id: string, busy: boolean) => void;
  } = $props();
  let pdf = $state<Reader>();
  let image = $state<ImageViewer>();
  let markdown = $state<MarkdownViewer>();
  let commentsOpen = $state(false);
  let selectedCommentId = $state<string | null>(null);
  // The comment the user clicked, which the next selection can move. Writing a
  // new comment also selects it, but is not a request to move it.
  let pickedId = $state<string | null>(null);
  let movableId = $derived.by(() => {
    if (!commentsOpen || fullscreen || pickedId !== selectedCommentId) return;
    const kind =
      doc.format === 'pdf' || doc.format === 'markdown' ? doc.format : 'image';
    return doc.comments.find(
      (comment) =>
        comment.id === pickedId &&
        comment.status === 'open' &&
        comment.anchor.kind === kind,
    )?.id;
  });
  let draft = $state<CommentDraft | undefined>();
  let submitting = $state(false);
  let composerError = $state('');
  let busyCommentId = $state<string | null>(null);
  let placements = $state<Record<string, Placement>>({});
  let activeDocId = untrack(() => doc.id);

  $effect(() => {
    const id = doc.id;
    if (id !== activeDocId) {
      activeDocId = id;
      draft = undefined;
      composerError = '';
      selectedCommentId = null;
      pickedId = null;
      busyCommentId = null;
      placements = {};
    }
  });

  export async function save() {
    if (doc.format === 'pdf') await pdf?.save();
    else if (doc.format === 'markdown') await markdown?.save();
    else await image?.save();
  }
  export function print() {
    if (doc.format === 'pdf') pdf?.print();
    else if (doc.format === 'markdown') markdown?.print();
    else image?.print();
  }
  export function exportPdf() {
    if (doc.format === 'markdown') markdown?.exportPdf();
  }
  async function dismissAnnotation(id: string, token: string) {
    try {
      await invoke('dismiss_annotation', { id, token });
    } catch (error) {
      onerror(id, String(error));
    }
  }
  function startComment(nextDraft: CommentDraft) {
    draft = nextDraft;
    composerError = '';
  }
  function selectCommentFromOverlay(commentId: string) {
    selectedCommentId = commentId;
    pickedId = commentId;
    commentsOpen = true;
    if (doc.format === 'pdf') void pdf?.revealComment(commentId);
    else void focusComment(doc.id, commentId).catch(() => {});
  }
  async function submitDraft(body: string) {
    if (!draft || submitting) return;
    submitting = true;
    composerError = '';
    try {
      const created = await addComment(doc.id, draft.anchor, body);
      draft = undefined;
      selectedCommentId = created.id;
      pickedId = null;
    } catch (error) {
      composerError = String(error);
    } finally {
      submitting = false;
    }
  }
  function keyboard(event: KeyboardEvent) {
    if (draft || fullscreen) return;
    if (
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey &&
      (event.code === 'KeyC' || event.key.toLowerCase() === 'c')
    ) {
      event.preventDefault();
      commentsOpen = !commentsOpen;
    }
  }
  async function handleMove(anchor: CommentAnchor) {
    const commentId = movableId;
    if (!commentId) return;
    // One click, one move: moving again takes picking the comment again.
    pickedId = null;
    try {
      await moveComment(doc.id, commentId, anchor);
    } catch (error) {
      onerror(doc.id, String(error));
    }
  }
  async function handleSelectFromPanel(comment: Comment) {
    selectedCommentId = comment.id;
    pickedId = comment.id;
    try {
      // A PDF comment may have moved from its saved page, which only the
      // viewer knows.
      if (doc.format === 'pdf') await pdf?.revealComment(comment.id);
      else await focusComment(doc.id, comment.id);
      if (doc.format === 'markdown') {
        await markdown?.revealComment(comment);
      }
    } catch (error) {
      onerror(doc.id, String(error));
    }
  }
  async function handleReply(commentId: string, body: string) {
    busyCommentId = commentId;
    try {
      await replyComment(doc.id, commentId, body);
    } finally {
      busyCommentId = null;
    }
  }
  async function handleSetStatus(commentId: string, status: CommentStatus) {
    busyCommentId = commentId;
    try {
      await setCommentStatus(doc.id, commentId, status);
    } finally {
      busyCommentId = null;
    }
  }
  async function handleDelete(commentId: string) {
    busyCommentId = commentId;
    try {
      await deleteComment(doc.id, commentId);
      if (selectedCommentId === commentId) selectedCommentId = null;
    } finally {
      busyCommentId = null;
    }
  }
</script>

<svelte:window onkeydown={keyboard} />
{#snippet commentsPanel()}
  {#if commentsOpen && !fullscreen}
    <CommentsPanel
      comments={doc.comments}
      {placements}
      selectedId={selectedCommentId}
      busyId={busyCommentId}
      onclose={() => (commentsOpen = false)}
      onselect={(comment) => void handleSelectFromPanel(comment)}
      onreply={handleReply}
      onsetstatus={handleSetStatus}
      ondelete={handleDelete}
    />
  {/if}
{/snippet}
<div class="document-stage">
  <div class="document-main">
    {#if doc.format === 'pdf'}
      <Reader
        {doc}
        {pageColors}
        {recolorPages}
        {onpagecolors}
        {commentsOpen}
        {commentsPanel}
        {selectedCommentId}
        ontogglecomments={() => (commentsOpen = !commentsOpen)}
        onstartcomment={startComment}
        onselectcomment={selectCommentFromOverlay}
        {movableId}
        onmovecomment={handleMove}
        onplaced={(next) => (placements = next)}
        {onerror}
        {onbusy}
        bind:this={pdf}
      />
    {:else if doc.format === 'markdown'}
      {#key doc.id}
        <MarkdownViewer
          {doc}
          {fullscreen}
          {commentsOpen}
          {commentsPanel}
          {selectedCommentId}
          ontogglecomments={() => (commentsOpen = !commentsOpen)}
          onstartcomment={startComment}
          onselectcomment={selectCommentFromOverlay}
          {movableId}
          onmovecomment={handleMove}
          {onfullscreen}
          {onerror}
          {onbusy}
          bind:this={markdown}
        />
      {/key}
    {:else}
      {#key doc.id}
        <ImageViewer
          {doc}
          {fullscreen}
          {commentsOpen}
          {commentsPanel}
          {selectedCommentId}
          ontogglecomments={() => (commentsOpen = !commentsOpen)}
          onstartcomment={startComment}
          onselectcomment={selectCommentFromOverlay}
          {movableId}
          onmovecomment={handleMove}
          {onfullscreen}
          {onerror}
          {onbusy}
          bind:this={image}
        />
      {/key}
    {/if}
    {#if doc.annotation}
      {@const annotation = doc.annotation}
      <div class="annotation-message" aria-label="Annotation">
        <span role="status">{annotation.message || 'Annotation'}</span>
        <button
          aria-label="Dismiss annotation"
          title="Dismiss annotation"
          onclick={() => void dismissAnnotation(doc.id, annotation.token)}
          >×</button
        >
      </div>
    {/if}
  </div>
  {#if draft}
    <CommentComposer
      {draft}
      {submitting}
      error={composerError}
      onsubmit={submitDraft}
      oncancel={() => {
        draft = undefined;
        composerError = '';
      }}
    />
  {/if}
</div>

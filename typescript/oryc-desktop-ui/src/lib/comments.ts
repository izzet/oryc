import { invoke } from '@tauri-apps/api/core';
import type { Comment, CommentAnchor, CommentStatus } from './types';
import type { Placement } from './pdf/anchor';

export interface CommentDraft {
  anchor: CommentAnchor;
  summary: string;
  preview?: string | null;
}

function truncateText(value: string, maxLength: number): string {
  const normalized = value.replace(/\s+/g, ' ').trim();
  if (normalized.length <= maxLength) return normalized;
  return `${normalized.slice(0, maxLength - 1)}…`;
}

export function commentAnchorSummary(anchor: CommentAnchor): string {
  switch (anchor.kind) {
    case 'image':
      return `${anchor.rect.width} × ${anchor.rect.height} px at (${anchor.rect.x}, ${anchor.rect.y})`;
    case 'pdf':
      if (anchor.quote) {
        return `Page ${anchor.page} · “${truncateText(anchor.quote, 44)}”`;
      }
      return `Page ${anchor.page} region`;
    case 'markdown':
      if (anchor.heading && anchor.quote) {
        return `${truncateText(anchor.heading, 28)} · “${truncateText(anchor.quote, 36)}”`;
      }
      if (anchor.heading) return truncateText(anchor.heading, 52);
      if (anchor.quote) return `“${truncateText(anchor.quote, 48)}”`;
      return 'Document';
  }
}

/** How a card describes a comment, given where its words are now. */
export function placedSummary(
  anchor: CommentAnchor,
  placement: Placement | undefined,
): { summary: string; warning: string | null } {
  if (anchor.kind !== 'pdf' || !anchor.quote || !placement) {
    return { summary: commentAnchorSummary(anchor), warning: null };
  }
  if (placement.state === 'found') {
    const moved = { ...anchor, page: placement.page };
    return { summary: commentAnchorSummary(moved), warning: null };
  }
  return {
    summary: `Was on page ${anchor.page}`,
    warning:
      placement.state === 'missing'
        ? 'Text not found'
        : `Found in ${placement.count} places`,
  };
}

export function commentDraftPreview(anchor: CommentAnchor): string | null {
  if ((anchor.kind === 'pdf' || anchor.kind === 'markdown') && anchor.quote) {
    return truncateText(anchor.quote, 140);
  }
  return null;
}

/** What a moved comment quoted first and quotes now, when they differ. */
export function movedQuotes(
  comment: Comment,
): { was: string; now: string | null } | null {
  if (!comment.moved) return null;
  const was = commentDraftPreview(comment.moved.from);
  const now = commentDraftPreview(comment.anchor);
  return was && was !== now ? { was, now } : null;
}

export function formatCommentTime(timestamp: number): string {
  const timestampMs = timestamp > 1e12 ? timestamp : timestamp * 1000;
  const deltaSeconds = Math.max(
    0,
    Math.floor((Date.now() - timestampMs) / 1000),
  );
  if (deltaSeconds < 60) return 'just now';
  if (deltaSeconds < 3600) return `${Math.floor(deltaSeconds / 60)}m ago`;
  if (deltaSeconds < 86400) return `${Math.floor(deltaSeconds / 3600)}h ago`;
  return new Date(timestampMs).toLocaleDateString();
}

export function addComment(
  id: string,
  anchor: CommentAnchor,
  body: string,
): Promise<Comment> {
  return invoke<Comment>('add_comment', { id, anchor, body });
}

export function moveComment(
  id: string,
  commentId: string,
  anchor: CommentAnchor,
): Promise<Comment> {
  return invoke<Comment>('move_comment', { id, commentId, anchor });
}

export function replyComment(
  id: string,
  commentId: string,
  body: string,
): Promise<Comment> {
  return invoke<Comment>('reply_comment', { id, commentId, body });
}

export function setCommentStatus(
  id: string,
  commentId: string,
  status: CommentStatus,
): Promise<Comment> {
  return invoke<Comment>('set_comment_status', { id, commentId, status });
}

export function deleteComment(id: string, commentId: string): Promise<void> {
  return invoke<void>('delete_comment', { id, commentId });
}

export function focusComment(id: string, commentId: string): Promise<void> {
  return invoke<void>('focus_comment', { id, commentId });
}

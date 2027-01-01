<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Challenge, DocumentInfo } from '../../lib/types';
  import { documentStatus, type Presentation } from './status';

  let {
    doc,
    challenges,
    rendering,
    renderError,
    errorLine,
    onretry,
    onbrowse,
    tools,
  }: {
    doc: DocumentInfo;
    challenges: Challenge[];
    rendering: boolean;
    renderError: string;
    errorLine: number;
    onretry: () => void;
    onbrowse: () => void;
    /** The open viewer's readout and tool toggles. */
    tools?: Snippet;
  } = $props();
  let presentation = $derived(
    documentStatus(doc, challenges, rendering, renderError, errorLine),
  );
  let label = $derived(presentation.label);
  let tone = $derived(presentation.tone);
  let transient = $derived(!!presentation.transient);
  let hasPreview = $derived(!!doc.confirmed);
  let details = $state<HTMLDivElement>();
  $effect(() => {
    if (challenges.some((challenge) => challenge.owner === doc.id))
      details?.hidePopover();
  });
  let visible = $state<{ label: string; tone: Presentation['tone'] }>({
    label: 'Opening…',
    tone: 'busy',
  });
  $effect(() => {
    const next = { label, tone };
    if (transient && hasPreview) {
      const timer = setTimeout(() => {
        visible = next;
      }, 300);
      return () => clearTimeout(timer);
    }
    visible = next;
  });
</script>

<footer class="status-bar">
  <span class="source-chip"
    >{doc.target.kind === 'remote' ? 'SSH' : 'LOCAL'}</span
  >
  <span class="document-path" title={doc.target.path}
    >{doc.target.kind === 'remote' ? doc.target.host : 'Local'} · {doc.target
      .path}</span
  >
  {#if tools}
    {@render tools()}
    <span class="separator"></span>
  {/if}
  <button
    class="document-status"
    class:status-busy={visible.tone === 'busy'}
    class:status-warning={visible.tone === 'warning'}
    class:status-error={visible.tone === 'error'}
    popovertarget="document-status-details"
    aria-label="Status details"
    aria-describedby="document-status-label"
    title={presentation.detail}
  >
    <span class="status-indicator" aria-hidden="true"></span>
    <span id="document-status-label" role="status" aria-live="polite"
      >{visible.label}</span
    >
  </button>
  <button
    class="status-refresh"
    onclick={onretry}
    aria-label="Check for updates or reconnect"
    title="Check for updates or reconnect">↻</button
  >
</footer>
<div
  bind:this={details}
  id="document-status-details"
  class="status-details"
  popover="auto"
  role="dialog"
  aria-labelledby="status-details-title"
  tabindex="-1"
>
  <h3 id="status-details-title">
    {presentation.title ?? presentation.label}
  </h3>
  <p class="status-detail-message">
    {presentation.detail || 'No additional details.'}
  </p>
  {#if hasPreview && presentation.tone !== 'normal'}<p class="muted">
      The last valid preview remains available while updates are retried.
    </p>{/if}
  <div class="status-detail-actions">
    <button onclick={onretry}
      >{['disconnected', 'reconnecting'].includes(doc.status)
        ? 'Reconnect'
        : 'Check again'}</button
    >
    {#if doc.target.kind === 'remote' && ['disconnected', 'reconnecting', 'unavailable'].includes(doc.status)}<button
        onclick={() => {
          details?.hidePopover();
          onbrowse();
        }}>Browse SSH…</button
      >{/if}
    <button popovertarget="document-status-details" popovertargetaction="hide"
      >Close</button
    >
  </div>
</div>

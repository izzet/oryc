<script lang="ts">
  import { untrack } from 'svelte';
  import type { CitationEntry, CitationPreview } from '../../lib/pdf/citations';
  let {
    preview,
    host,
    onaction,
  }: {
    preview: CitationPreview;
    host: HTMLElement;
    onaction: (
      action: 'hold' | 'leave' | 'hover' | 'unhover' | 'go' | 'close',
      label?: string,
    ) => void;
  } = $props();
  let card: HTMLDivElement;
  let content: HTMLDivElement;
  let left = $state(0),
    top = $state(0),
    ready = $state(false);
  let copied = $state('');
  let maxHeight = $state<number>();
  let selectedIndex = $state(0);
  let selectionKey = '';
  let copyRequest = 0;
  let group = $derived(preview.citation.group);
  let entries = $derived<CitationEntry[]>(
    group?.entries ?? [
      {
        label: preview.citation.reference.label,
        reference: preview.citation.reference,
        destination: preview.citation.destination,
      },
    ],
  );
  let heading = $derived(
    group
      ? `References ${group.label}`
      : `Reference ${preview.citation.reference.label}`,
  );
  let entry = $derived(entries[selectedIndex] ?? entries[0]);
  $effect(() => {
    const key = group?.key ?? `single:${preview.citation.reference.label}`;
    untrack(() => {
      if (selectionKey !== key) {
        selectionKey = key;
        selectedIndex = 0;
      }
    });
  });
  function choose(index: number, focus = false) {
    if (index < 0 || index >= entries.length || index === selectedIndex) return;
    const focused = document.activeElement;
    const disablingFocusedArrow =
      (index === entries.length - 1 &&
        focused?.getAttribute('aria-label') === 'Next reference') ||
      (index === 0 &&
        focused?.getAttribute('aria-label') === 'Previous reference');
    selectedIndex = index;
    copied = '';
    copyRequest++;
    content.scrollTop = 0;
    // Keep keyboard focus inside the card before its focused arrow is disabled.
    if (focus || disablingFocusedArrow)
      card
        .querySelector<HTMLButtonElement>(`[data-citation-index="${index}"]`)
        ?.focus({ preventScroll: true });
  }
  $effect(() => {
    const current = preview;
    copied = '';
    copyRequest++;
    return untrack(() => {
      let placed = false,
        previousWidth = 0,
        previousHeight = 0;
      const place = () => {
        if (!card) return;
        const margin = 8;
        left = Math.max(
          margin,
          Math.min(
            current.anchor.left,
            host.clientWidth - card.offsetWidth - margin,
          ),
        );
        // Choose the side once. Reference/copy-status height changes must not
        // move the pager away from the pointer or flip it across the citation.
        if (
          !placed ||
          previousWidth !== host.clientWidth ||
          previousHeight !== host.clientHeight
        ) {
          const height = Math.min(
            card.scrollHeight +
              Math.max(0, content.scrollHeight - content.clientHeight) +
              card.offsetHeight -
              card.clientHeight,
            host.clientHeight - margin * 2,
          );
          const below = Math.max(margin, current.anchor.bottom + margin);
          top =
            below + height <= host.clientHeight - margin
              ? below
              : Math.max(margin, current.anchor.top - height - margin);
          placed = true;
          previousWidth = host.clientWidth;
          previousHeight = host.clientHeight;
        }
        maxHeight = Math.max(0, host.clientHeight - top - margin);
        ready = true;
      };
      const observer = new ResizeObserver(place);
      observer.observe(card);
      observer.observe(host);
      place();
      return () => observer.disconnect();
    });
  });
  async function copy(entry: CitationEntry) {
    if (!entry.reference) return;
    const text = entry.reference.text;
    const request = ++copyRequest;
    try {
      await navigator.clipboard.writeText(text);
      if (request === copyRequest)
        copied = group ? `Reference ${entry.label} copied` : 'Copied';
    } catch {
      if (request === copyRequest)
        copied = 'Copy failed. Select the reference text to copy it.';
    }
  }
</script>

<div
  id="oryc-citation-preview"
  class="citation-preview"
  role="dialog"
  aria-modal="false"
  aria-label={heading}
  tabindex="-1"
  bind:this={card}
  style:left={`${left}px`}
  style:top={`${top}px`}
  style:visibility={ready ? 'visible' : 'hidden'}
  style:max-height={maxHeight === undefined ? undefined : `${maxHeight}px`}
  onpointerenter={() => onaction('hover')}
  onpointerleave={() => onaction('unhover')}
  onfocusin={() => onaction('hold')}
  onfocusout={(e) => {
    if (!(e.relatedTarget instanceof Node) || !card.contains(e.relatedTarget))
      onaction('leave');
  }}
  onkeydown={(e) => {
    if (
      !group ||
      e.altKey ||
      e.ctrlKey ||
      e.metaKey ||
      e.shiftKey ||
      !(e.target instanceof Element) ||
      !e.target.closest('.citation-selector, .citation-pager')
    )
      return;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      choose(selectedIndex + (e.key === 'ArrowLeft' ? -1 : 1), true);
    }
  }}
>
  <div class="citation-heading">
    <div
      class="citation-selector"
      role="group"
      aria-label={group ? 'Choose reference' : heading}
    >
      <span aria-hidden="true">[</span
      >{#each entries as item, index (item.label)}
        {#if index > 0}<span aria-hidden="true">,</span>{/if}
        {#if group}<button
            data-citation-index={index}
            aria-label={`Show reference ${item.label}`}
            aria-current={index === selectedIndex ? 'true' : undefined}
            aria-controls="citation-active-entry"
            onclick={() => choose(index)}>{item.label}</button
          >{:else}<span class="citation-number" aria-current="true"
            >{item.label}</span
          >{/if}
      {/each}<span aria-hidden="true">]</span>
    </div>
    {#if group}
      <span
        class="citation-position muted"
        aria-live="polite"
        aria-atomic="true">{selectedIndex + 1} / {entries.length}</span
      >
      <div class="citation-pager" role="group" aria-label="Browse references">
        <button
          aria-label="Previous reference"
          disabled={selectedIndex === 0}
          onclick={() => choose(selectedIndex - 1)}
          ><svg
            width="16"
            height="16"
            viewBox="0 0 16 16"
            fill="none"
            aria-hidden="true"
            ><path
              d="m10 3-5 5 5 5"
              stroke="currentColor"
              stroke-width="1.5"
            /></svg
          ></button
        >
        <button
          aria-label="Next reference"
          disabled={selectedIndex === entries.length - 1}
          onclick={() => choose(selectedIndex + 1)}
          ><svg
            width="16"
            height="16"
            viewBox="0 0 16 16"
            fill="none"
            aria-hidden="true"
            ><path
              d="m6 3 5 5-5 5"
              stroke="currentColor"
              stroke-width="1.5"
            /></svg
          ></button
        >
      </div>
    {/if}
    <button
      aria-label="Close reference preview"
      onclick={() => onaction('close')}>×</button
    >
  </div>
  <div class="citation-content" bind:this={content}>
    <section
      id="citation-active-entry"
      class="citation-entry"
      data-reference-label={entry.label}
      aria-label={`Reference ${entry.label}`}
    >
      {#if entry.reference}
        {#if entry.reference.kind === 'excerpt'}<p class="citation-note">
            Partial reference excerpt
          </p>{/if}
        <div class="citation-text">{entry.reference.text}</div>
        <div class="citation-actions">
          <button onclick={() => onaction('go', entry.label)}
            >Go to reference</button
          >
          <button onclick={() => copy(entry)}
            >Copy {entry.reference.kind === 'entry'
              ? 'reference'
              : 'excerpt'}</button
          >
          <span class="muted">Page {entry.reference.page}</span>
        </div>
      {:else}
        <p class="citation-note">
          Reference {entry.label} could not be resolved from this PDF.
        </p>
      {/if}
    </section>
    <div class="citation-status" role="status">
      {copied}
    </div>
  </div>
</div>

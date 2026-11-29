<script lang="ts">
  import type { DocumentInfo } from '../../lib/types';
  import Reader from '../reader/Reader.svelte';
  import ImageViewer from '../image/ImageViewer.svelte';
  import MarkdownViewer from '../markdown/MarkdownViewer.svelte';
  let {
    doc,
    fullscreen,
    onfullscreen,
    onerror,
    onbusy,
  }: {
    doc: DocumentInfo;
    fullscreen: boolean;
    onfullscreen: (value: boolean) => Promise<void>;
    onerror: (id: string, message: string) => void;
    onbusy: (id: string, busy: boolean) => void;
  } = $props();
  let pdf = $state<Reader>();
  let image = $state<ImageViewer>();
  let markdown = $state<MarkdownViewer>();

  export async function save() {
    if (doc.format === 'pdf') await pdf?.save();
    else if (doc.format === 'markdown') await markdown?.save();
    else await image?.save();
  }
</script>

{#if doc.format === 'pdf'}
  <Reader {doc} {onerror} {onbusy} bind:this={pdf} />
{:else if doc.format === 'markdown'}
  {#key doc.id}
    <MarkdownViewer {doc} {onerror} {onbusy} bind:this={markdown} />
  {/key}
{:else}
  {#key doc.id}
    <ImageViewer
      {doc}
      {fullscreen}
      {onfullscreen}
      {onerror}
      {onbusy}
      bind:this={image}
    />
  {/key}
{/if}

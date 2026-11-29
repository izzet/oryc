<script lang="ts">
  import type { DocumentInfo } from '../../lib/types';
  import Reader from '../reader/Reader.svelte';
  import ImageViewer from '../image/ImageViewer.svelte';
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

  export async function save() {
    await (doc.format === 'pdf' ? pdf?.save() : image?.save());
  }
</script>

{#if doc.format === 'pdf'}
  <Reader {doc} {onerror} {onbusy} bind:this={pdf} />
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

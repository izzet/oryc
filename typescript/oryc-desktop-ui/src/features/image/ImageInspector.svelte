<script lang="ts">
  import SidePanel from '../shell/SidePanel.svelte';
  import { colorText, type Pixel } from '../../lib/image/pixels';
  import type { Rectangle, Size } from '../../lib/image/viewport';

  let {
    name,
    kind,
    size,
    bytes,
    hover,
    samples,
    selection,
    format = $bindable('hex'),
    oncopy,
    onclear,
    onclose,
  }: {
    name: string;
    kind: string;
    size: Size;
    bytes: number;
    hover: Pixel | undefined;
    samples: Pixel[];
    selection: Rectangle | undefined;
    format: 'hex' | 'rgb';
    oncopy: (value: string) => void;
    onclear: () => void;
    onclose: () => void;
  } = $props();

  const fileSize = (bytes: number) =>
    bytes < 1024
      ? `${bytes} B`
      : bytes < 1024 ** 2
        ? `${(bytes / 1024).toFixed(1)} KiB`
        : `${(bytes / 1024 ** 2).toFixed(1)} MiB`;
  const coordinates = (pixel: Pixel) => `${pixel.x}, ${pixel.y}`;
  const selectionText = (selection: Rectangle) =>
    `${selection.x}, ${selection.y}, ${selection.width} × ${selection.height} px`;
</script>

<SidePanel
  name="image-inspector"
  side="right"
  label="Image inspector"
  title="Inspector"
  closeLabel="Close inspector"
  {onclose}
>
  <div class="image-inspector-body">
    <div class="image-inspector-heading">
      <strong title={name}>{name}</strong>
      <span class="muted"
        >{kind.toUpperCase()} · {size.width} × {size.height} px · {fileSize(
          bytes,
        )}</span
      >
    </div>
    <label class="image-inspector-format">
      Color format
      <select bind:value={format}
        ><option value="hex">HEX</option><option value="rgb">RGB</option
        ></select
      >
    </label>
    {#snippet sample(label: string, pixel: Pixel | undefined)}
      <div class="image-sample">
        <span
          class="image-swatch"
          style:background={pixel ? colorText(pixel, 'rgb') : 'transparent'}
        ></span>
        <div>
          <strong>{label}</strong><small
            >{pixel ? coordinates(pixel) : '—'}</small
          >
        </div>
        {#if pixel?.rgba}
          <button
            title="Copy color"
            onclick={() => oncopy(colorText(pixel, format))}
            >{colorText(pixel, format)}</button
          >
        {/if}
      </div>
    {/snippet}
    {@render sample('Hover', hover)}
    {@render sample('Pinned', samples[0])}
    <div class="image-inspector-group">
      <strong>Selection</strong>
      {#if selection}
        <button
          title="Copy selection"
          onclick={() => oncopy(selectionText(selection))}
          >{selectionText(selection)}</button
        >
      {:else}
        <small class="muted">Right-drag to measure</small>
      {/if}
    </div>
    <div class="image-inspector-group">
      <strong>Sample history</strong>
      <div class="image-inspector-actions">
        <button
          disabled={!samples.length}
          onclick={() =>
            oncopy(
              samples
                .map((p) => `${coordinates(p)}\t${colorText(p, format)}`)
                .join('\n'),
            )}>Copy all</button
        >
        <button disabled={!samples.length} onclick={onclear}>Clear</button>
      </div>
      {#each samples as pixel, i (i)}
        <button
          class="image-history-row"
          title="Copy color"
          onclick={() => oncopy(colorText(pixel, format))}
        >
          <span class="image-swatch" style:background={colorText(pixel, 'rgb')}
          ></span>
          <span>{coordinates(pixel)}</span><code
            >{colorText(pixel, format)}</code
          >
        </button>
      {/each}
    </div>
  </div>
</SidePanel>

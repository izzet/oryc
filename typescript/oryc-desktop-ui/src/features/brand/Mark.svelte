<script lang="ts">
  let {
    height = 26,
    detailed = false,
    lit = false,
  }: { height?: number; detailed?: boolean; lit?: boolean } = $props();
  const page =
    'M96 32H160V80L224 144V160H128V176H208V192H160V224H48V80H96ZM80 32V64H48Z';
  const eye = 'M135 112A23 23 0 1 0 89 112A23 23 0 1 0 135 112Z';
  // The small cut has one text line and a larger nostril so it stays crisp.
  const small = 'M176 120H192V136H176ZM64 192H128V208H64Z';
  const large = 'M176 124H190V136H176ZM64 180H112V190H64ZM64 200H136V210H64Z';
</script>

<svg
  viewBox="48 32 176 192"
  {height}
  width={(height * 176) / 192}
  aria-hidden="true"
>
  <path
    fill="currentColor"
    fill-rule="evenodd"
    d={page + eye + (detailed ? large : small)}
  />
  {#if lit}<circle cx="112" cy="112" r="23" fill="var(--accent)" />{/if}
</svg>

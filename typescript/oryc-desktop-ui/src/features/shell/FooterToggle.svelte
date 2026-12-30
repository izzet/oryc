<script lang="ts" module>
  const icons = {
    crosshair:
      'M8 3.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9ZM8 1v4M8 11v4M1 8h4M11 8h4',
    dark: 'M13.5 9.6A5.8 5.8 0 0 1 6.4 2.5a5.8 5.8 0 1 0 7.1 7.1Z',
    wide: 'M1.5 3v10M14.5 3v10M4 8h8M6 6 4 8l2 2M10 6l2 2-2 2',
  };
</script>

<script lang="ts">
  // An on/off tool in the status bar. On is a fill as well as the accent color.
  let {
    icon,
    label,
    pressed,
    onclick,
  }: {
    icon: keyof typeof icons;
    label: string;
    pressed: boolean;
    onclick: () => void;
  } = $props();
</script>

<button
  type="button"
  class="footer-toggle"
  aria-pressed={pressed}
  title={`${label}: ${pressed ? 'on' : 'off'}`}
  {onclick}
>
  <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"
    ><path d={icons[icon]} /></svg
  >{label}
</button>

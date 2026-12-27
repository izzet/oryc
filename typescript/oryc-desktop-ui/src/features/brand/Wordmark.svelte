<script lang="ts">
  let { height = 13 }: { height?: number } = $props();
</script>

<svg
  viewBox="0 0 391 100"
  {height}
  width={height * 3.91}
  role="img"
  aria-label="Oryc"
>
  <g fill="currentColor" fill-rule="evenodd">
    <path
      d="M24 0H76L100 24V76L76 100H24L0 76V24ZM34 24L24 34V66L34 76H66L76 66V34L66 24Z"
    />
    <path
      transform="translate(116 0)"
      d="M0 0H60L82 22V44L65 61L88 100H60L41 68H24V100H0ZM24 24V46H50L58 38V32L50 24Z"
    />
    <path
      transform="translate(208 0)"
      d="M0 0H28L46 34L64 0H92L58 62V100H34V62Z"
    />
    <path
      transform="translate(303 0)"
      d="M24 0H66L88 22L71 39L56 24H34L24 34V66L34 76H56L71 61L88 78L66 100H24L0 76V24Z"
    />
  </g>
</svg>

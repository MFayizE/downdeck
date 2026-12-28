<script lang="ts">
  /**
   * The Downdeck symbol, with the outlined wordmark beside it if `wordmark` is set. The symbol uses
   * `--accent`, because the cobalt of the logo has too little contrast on dark surfaces.
   */
  let { size = 24, wordmark = false }: { size?: number; wordmark?: boolean } = $props();
</script>

<svg
  height={size}
  viewBox={wordmark ? "8 6 527 109" : "0 0 120 120"}
  role={wordmark ? "img" : undefined}
  aria-label={wordmark ? "Downdeck" : undefined}
  aria-hidden={wordmark ? undefined : "true"}
  class="brand-mark"
>
  <g class="symbol">
    <path d="M22 10L60 30L98 10V25L60 45L22 25z" />
    <path d="M22 32L60 52L98 32V47L60 67L22 47z" />
    <path d="M22 54L60 74L98 54V69L60 89L22 69z" />
    <rect x="10" y="96" width="100" height="15" rx="5.5" />
  </g>
  {#if wordmark}
    <path
      class="word"
      transform="translate(143.6 82) scale(.795)"
      d="M7 0v-72h32q9 1 15 6 6 5 9 13 3 8 3 17 0 9-3 17-3 8-9 13-6 5-15 6h-9zm14-13h17q5-1 8-5 3-3 4-8 2-5 2-10 0-5-2-10-1-5-4-8-3-4-8-5h-17zm78 15q-8 0-14-4-6-4-10-10-3-7-3-15 0-8 3-15 4-6 10-10 6-4 14-4 8 0 14 4 7 4 10 10 3 7 3 15 0 8-3 15-3 6-10 10-6 4-14 4zm0-13q7 0 10-5 3-4 3-11 0-7-3-11-3-5-10-5-4 0-7 2-3 2-4 6-2 3-2 8 0 7 3 12 4 4 10 4zm45 11l-17-54h14l9 32 10-32h12l10 32 9-32h14l-17 54h-10l-12-35-12 35zm103 0v-30q0-3-1-6-1-3-4-5-2-2-6-2-2 0-4 1-2 0-4 2-2 1-3 4-1 4-1 9l-8-4q0-7 3-12 3-6 8-9 5-4 13-4 6 0 10 3 4 2 7 5 2 3 3 7 1 3 1 6v35zm-37 0v-54h12v18h2v36zm82 2q-8 0-13-4-6-4-9-10-3-7-3-15 0-8 3-15 3-6 9-10 6-4 13-4 8 0 13 4 6 4 8 10 3 7 3 15 0 8-3 15-2 6-8 10-5 4-13 4zm2-13q5 0 7-2 3-2 4-5 1-4 1-9 0-5-1-9-1-3-4-5-2-2-7-2-4 0-7 2-3 2-4 6-2 3-2 8 0 5 2 8 1 4 4 6 3 2 7 2zm12 11v-37h-1v-35h13v72zm48 2q-8 0-14-4-7-4-10-10-4-6-4-14 0-9 4-16 3-6 9-10 7-4 15-4 8 0 14 4 6 4 9 12 3 7 2 17h-14v-5q0-8-2-12-3-4-9-4-7 0-10 5-3 4-3 12 0 8 3 12 3 4 10 4 4 0 6-2 3-2 5-5l13 4q-3 7-9 11-7 5-15 5zm-18-25v-10h36v10zm75 25q-9 0-15-4-6-4-9-10-3-7-3-15 0-8 3-15 3-6 9-10 7-4 15-4 9 0 16 5 6 5 8 13l-13 4q-2-4-5-6-3-3-6-3-5 0-7 2-3 2-4 6-2 3-2 8 0 7 3 11 3 5 10 5 4 0 7-2 2-2 3-6l14 3q-2 8-9 13-6 5-15 5zm31-2v-72h14v44l18-26h17l-20 27 21 27h-18l-18-26v26z"
    />
  {/if}
</svg>

<style>
  .brand-mark {
    display: block;
    flex-shrink: 0;
  }
  .symbol {
    fill: var(--accent);
  }
  .word {
    fill: var(--text-primary);
  }
</style>

<script lang="ts">
  import { api } from "../ipc";
  import type { NewVersion } from "../newVersion.svelte";

  let { newVersion }: { newVersion: NewVersion } = $props();

  const { update } = $derived(newVersion);
  const text = $derived(
    update.busy
      ? `Loading Downdeck ${newVersion.found}. After that, Downdeck starts again.`
      : (update.error ?? update.notice ?? `Downdeck ${newVersion.found} is available.`),
  );
</script>

<span role="status">{text}</span>
{#if newVersion.canUpdate}
  <button
    type="button"
    class="btn small primary"
    disabled={update.busy}
    onclick={() => void update.run("The update did not work.", api.installUpdate)}
  >
    Update now
  </button>
{/if}
<button
  type="button"
  class="btn small"
  onclick={() =>
    void update.run("The page could not be opened.", () => api.openReleasePage(newVersion.found!))}
>
  What is new
</button>

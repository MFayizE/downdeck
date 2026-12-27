<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../../ipc";
  import { anchor } from "../../settingsIndex";
  import { Task } from "../../task.svelte";
  import type { LinkProgramsView } from "../../types";
  import TaskMessage from "./TaskMessage.svelte";

  const KINDS = [
    ["magnet", "Magnet links"],
    ["torrent", "Torrent files"],
  ] as const;

  /** The system knows which program opens them. The portable version changes nothing there. */
  let programs = $state.raw<LinkProgramsView | null>(null);
  const task = new Task();
  const show = (answer: () => Promise<LinkProgramsView | null>) =>
    task.run("The program could not be changed.", async () => {
      programs = await answer();
    });
  const look = () => void show(api.getLinkPrograms);

  onMount(look);
</script>

<!-- The user may come back from the settings of the system. -->
<svelte:window onfocus={look} />

<!-- The place is there from the start: the search of the settings goes to it. -->
<div class="stack" id={anchor("links")}>
  {#if programs}
    {#each KINDS as [kind, label] (kind)}
      {@const { opener, name } = programs[kind]}
      <div class="setting">
        <span>
          <strong>{label}</strong>
          <span class="hint">{opener === "nobody" ? "No program" : (name ?? "Downdeck")} opens them.</span>
        </span>
        {#if opener !== "downdeck"}
          <button
            type="button"
            class="btn small"
            aria-label={`Open ${label.toLowerCase()} with Downdeck`}
            disabled={task.busy}
            onclick={() => void show(() => api.openLinksHere(kind))}
          >
            Use Downdeck
          </button>
        {/if}
      </div>
    {/each}
  {/if}
  <TaskMessage {task} />
</div>

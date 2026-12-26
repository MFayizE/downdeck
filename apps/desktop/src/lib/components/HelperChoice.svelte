<script lang="ts">
  import Icon from "../brand/Icon.svelte";
  import type { HelperPick } from "../helpers.svelte";
  import { isMac } from "../shortcuts";
  import StateIcon from "./StateIcon.svelte";

  /** The helper programs with what they are for: a tick for what is missing, a check for the rest. */
  let { pick }: { pick: HelperPick } = $props();
  const uid = $props.id();

  const COMMAND = "brew install ffmpeg";
  let copied = $state("");

  async function copy() {
    try {
      await navigator.clipboard.writeText(COMMAND);
      copied = "Copied.";
    } catch {
      copied = "Please select the text and copy it.";
    }
  }
</script>

<ul>
  {#each pick.groups as group, i (group.title)}
    <li>
      <label>
        {#if group.state === "missing"}
          <input
            type="checkbox"
            aria-label={group.title}
            aria-describedby={`${uid}-${i}`}
            disabled={pick.helpers.busy}
            checked={group.ticked}
            onchange={() => pick.toggle(group.title)}
          />
        {:else}
          <StateIcon tone={group.state === "ready" ? "ok" : ""} />
        {/if}
        <span>
          <span class="name">
            <strong>{group.title}</strong>
            {#if group.state === "ready"}<span class="badge ok">Ready</span>{/if}
          </span>
          <span id={`${uid}-${i}`}>
            <span class="hint">{group.text}</span>
            {#if group.state === "missing"}
              <span class="hint">{group.licence}</span>
            {:else if group.state === "by_hand"}
              <span class="hint">
                {#if isMac}
                  On a Mac it comes from Homebrew, the free package manager of brew.sh. Enter this in the
                  Terminal and come back. Downdeck finds it by itself. On a Mac with an Intel processor,
                  Homebrew has to build it first, and that takes long.
                {:else}
                  Install the package ffmpeg with the package manager of your system and come back. Downdeck
                  finds it by itself.
                {/if}
              </span>
            {/if}
          </span>
        </span>
      </label>
      {#if group.state === "by_hand" && isMac}
        <div class="command">
          <code>{COMMAND}</code>
          <button type="button" class="btn small" aria-label="Copy the command" onclick={() => void copy()}>
            <Icon name="copy" size={16} /><span>Copy</span>
          </button>
          <span class="hint" role="status">{copied}</span>
        </div>
      {/if}
    </li>
  {/each}
</ul>

<style>
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  label {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-3);
  }
  label:has(input:enabled) {
    cursor: pointer;
  }
  input {
    flex: none;
    margin: 2px;
  }
  .name {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .hint {
    display: block;
    overflow-wrap: anywhere;
  }
  .command {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    /* Under the text, not under its tick. */
    margin: var(--sp-2) 0 0 calc(20px + var(--sp-3));
  }
  code {
    padding: var(--sp-1) var(--sp-3);
    border: var(--hairline) solid var(--line-hairline);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    user-select: text;
  }
  .hint + .hint {
    margin-top: 2px;
  }
</style>

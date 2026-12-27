<script lang="ts">
  import { untrack } from "svelte";
  import { messageOf } from "../../errors";
  import { api } from "../../ipc";
  import type { DownloadRow } from "../../types";
  import Dialog from "../Dialog.svelte";

  /** Gives complete files another folder, and a single one another name. */
  let {
    rows,
    onMoved,
    onClose,
  }: { rows: DownloadRow[]; onMoved: () => void; onClose: () => void } = $props();

  const uid = $props.id();
  // The list goes on while the dialog is open.
  const files = untrack(() => rows);
  const one = files.length === 1 ? files[0] : undefined;
  let name = $state(one?.filename ?? "");
  let picked = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const now = [...new Set(files.map((file) => file.destDir))];
  const changed = $derived(picked !== null || (!!one && name.trim() !== one.filename));

  /** As in the file manager: typing replaces the name and leaves the ending. */
  function selectStem(input: HTMLInputElement) {
    input.setSelectionRange(0, name.lastIndexOf(".") > 0 ? name.lastIndexOf(".") : name.length);
  }

  async function browse() {
    try {
      picked = (await api.pickDirectory()).path ?? picked;
    } catch (err) {
      error = messageOf(err, "The folder picker could not be opened.");
    }
  }

  async function submit() {
    if (busy) return;
    if (!changed) return onClose();
    busy = true;
    error = null;
    for (const { id, filename } of files) {
      try {
        await api.moveDownload({
          id,
          ...(one && { filename: name.trim() }),
          ...(picked !== null && { folder: "picked" }),
        });
      } catch (err) {
        const why = messageOf(err, "The file could not be moved.");
        error ??= one ? why : `${filename}: ${why}`;
      }
    }
    busy = false;
    onMoved();
    if (error === null) onClose();
  }
</script>

<Dialog
  title={one ? "Rename or move" : `Move ${files.length} files`}
  subtitle={one?.filename}
  width={480}
  {onClose}
  onSubmit={() => void submit()}
>
  {#if one}
    <label class="field">
      <span>Name</span>
      <input
        type="text"
        required
        data-autofocus
        autocomplete="off"
        spellcheck="false"
        bind:value={name}
        onfocus={(e) => selectStem(e.currentTarget)}
      />
    </label>
  {/if}
  <div class="field">
    <label for={uid}>Folder</label>
    <div class="inline">
      <input
        id={uid}
        type="text"
        readonly
        value={picked ?? (now.length > 1 ? "Each file in its own folder" : now[0])}
      />
      <button type="button" class="btn" disabled={busy} onclick={() => void browse()}>Browse…</button>
    </div>
  </div>
  {#if error}<p class="message err" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <button type="button" class="btn" onclick={onClose}>Cancel</button>
    <button type="submit" class="btn primary" disabled={busy}>{busy ? "Moving…" : "Save"}</button>
  {/snippet}
</Dialog>

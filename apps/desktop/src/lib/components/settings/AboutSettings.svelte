<script lang="ts">
  import BrandMark from "../../brand/BrandMark.svelte";
  import { api } from "../../ipc";
  import { anchor } from "../../settingsIndex";
  import type { NewVersion } from "../../newVersion.svelte";
  import { Task } from "../../task.svelte";
  import type { AppInfoView, PortableStatus } from "../../types";
  import NewVersionActions from "../NewVersionActions.svelte";
  import SwitchRow from "./SwitchRow.svelte";
  import TaskMessage from "./TaskMessage.svelte";

  let {
    portable,
    newVersion,
    onOpenShortcuts,
  }: {
    portable: PortableStatus | null;
    newVersion: NewVersion;
    onOpenShortcuts: () => void;
  } = $props();

  let info = $state.raw<AppInfoView | null>(null);
  const version = new Task();
  const looking = new Task();
  const log = new Task();

  void version.run("The versions could not be read.", async () => {
    info = await api.getAppInfo();
  });

  const check = () =>
    looking.run("Could not check for updates.", async () => {
      await newVersion.look();
      if (!newVersion.found) return "This is the newest version.";
    });
</script>

<section class="panel" id={anchor("version")}>
  <div><BrandMark wordmark size={30} /></div>
  <TaskMessage task={version} />
  <dl class="facts">
    <dt>Version</dt>
    <dd>{info?.desktopVersion ?? "…"}</dd>
    <dt>Download service</dt>
    <dd>{info ? (info.daemonVersion ?? "Not connected") : "…"}</dd>
    <dt>System</dt>
    <dd>{info ? `${info.os} (${info.arch})` : (portable?.platform ?? "…")}</dd>
    <dt>Mode</dt>
    <dd>{portable?.portable ? "Portable" : "Installed"}</dd>
    {#if portable?.dataDir}
      <dt>Data folder</dt>
      <dd class="mono">{portable.dataDir}</dd>
    {/if}
  </dl>
  {#if portable?.caveat}<p class="message warn">{portable.caveat}</p>{/if}
  <div class="inline" id={anchor("log")}>
    <button
      type="button"
      class="btn"
      onclick={() => void log.run("The log could not be shown.", () => api.openLogFolder())}
    >
      Show the log
    </button>
    <span class="hint">Helps to find a fault. It holds no passwords and no complete links.</span>
  </div>
  <TaskMessage task={log} />
</section>

<section class="panel" id={anchor("updates")}>
  <h3>Updates</h3>
  <SwitchRow
    label="Tell me about new versions"
    hint="Asks GitHub once a day for the newest version. Nothing is installed by itself."
    checked={newVersion.on}
    onChange={(on) => newVersion.setOn(on)}
  />
  <div class="inline">
    <button type="button" class="btn" disabled={looking.busy} onclick={() => void check()}>
      Check for updates
    </button>
    {#if newVersion.found}<NewVersionActions {newVersion} />{/if}
  </div>
  <TaskMessage task={looking} />
</section>

<section class="panel" id={anchor("shortcuts")}>
  <h3>Keyboard shortcuts</h3>
  <div class="inline">
    <button type="button" class="btn" onclick={onOpenShortcuts}>
      Show shortcuts <kbd>F1</kbd>
    </button>
  </div>
</section>

<section class="panel" id={anchor("licenses")}>
  <h3>Licenses and privacy</h3>
  <dl class="facts">
    <dt>Downdeck</dt>
    <dd>MIT OR Apache-2.0</dd>
    <dt>Manrope typeface</dt>
    <dd>SIL Open Font License 1.1</dd>
    <dt>Feather icons</dt>
    <dd>MIT</dd>
  </dl>
  <p class="hint">
    The full texts are in the <code>licenses</code> folder of the installation. Downdeck collects no
    usage data. While it is idle, it contacts no server but GitHub, once a day, for the number of the
    newest version. You can switch this off above.
  </p>
</section>

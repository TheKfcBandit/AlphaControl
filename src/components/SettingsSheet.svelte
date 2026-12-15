<script lang="ts">
  import { app, connect, disconnect, updateSettings } from "../lib/state.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const connected = $derived(app.snapshot.status === "connected");
  let folder = $state(app.settings?.captureDir ?? "");

  const INTERVALS = [
    [500, "Twice a second"],
    [1000, "Every second"],
    [2000, "Every 2 seconds"],
    [5000, "Every 5 seconds"],
  ] as const;

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") onclose();
  }
</script>

<svelte:window {onkeydown} />

<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet" role="dialog" aria-modal="true" aria-labelledby="settings-title">
  <div class="top">
    <h1 id="settings-title">Settings</h1>
    <button class="quiet" onclick={onclose}>Done</button>
  </div>

  {#if app.settings}
    <label class="toggle">
      <input
        type="checkbox"
        checked={app.settings.autoConnect}
        onchange={(e) => updateSettings({ autoConnect: e.currentTarget.checked })}
      />
      <span>
        Connect automatically
        <small>Find the camera on start and whenever it is plugged back in.</small>
      </span>
    </label>

    <label class="toggle">
      <input
        type="checkbox"
        checked={app.settings.alwaysOnTop}
        onchange={(e) => updateSettings({ alwaysOnTop: e.currentTarget.checked })}
      />
      <span>
        Keep this window on top
        <small>Handy next to OBS or a call.</small>
      </span>
    </label>

    <label class="stack">
      <span>
        Check the camera
        <small>How often settings changed on the camera itself are picked up.</small>
      </span>
      <select
        value={app.settings.pollMs}
        onchange={(e) => updateSettings({ pollMs: Number(e.currentTarget.value) })}
      >
        {#each INTERVALS as [ms, label] (ms)}
          <option value={ms}>{label}</option>
        {/each}
      </select>
    </label>

    <label class="stack">
      <span>
        Folder for stills
        <small>Used when the camera is set to hand stills to the computer.</small>
      </span>
      <input
        type="text"
        bind:value={folder}
        placeholder={app.settings.effectiveCaptureDir}
        onchange={() => updateSettings({ captureDir: folder.trim() })}
      />
    </label>
  {/if}

  <div class="connection">
    {#if connected}
      <span>{app.snapshot.link}</span>
      <button onclick={() => disconnect()}>{app.snapshot.demo ? "Leave demo" : "Disconnect"}</button>
    {:else}
      <span>No camera connected</span>
      <button onclick={() => connect()}>Connect</button>
    {/if}
  </div>

  <p class="about">
    AlphaControl only reads and writes camera settings. It never asks the camera for USB live view.
  </p>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.55);
  }

  .sheet {
    position: fixed;
    left: 12px;
    right: 12px;
    top: 12px;
    max-height: calc(100% - 24px);
    overflow-y: auto;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 14px;
    padding: 14px 16px 16px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    box-shadow: 0 18px 50px rgb(0 0 0 / 0.5);
  }

  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h1 {
    font-size: 16px;
    font-weight: 600;
  }

  small {
    display: block;
    color: var(--muted);
    font-size: 12px;
    margin-top: 2px;
  }

  .toggle {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
  }

  .toggle input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
    margin-top: 2px;
  }

  .stack {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .connection {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    border-top: 1px solid var(--line);
    padding-top: 14px;
    color: var(--muted);
  }

  .connection span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .about {
    color: var(--faint);
    font-size: 12px;
  }
</style>

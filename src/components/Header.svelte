<script lang="ts">
  import { app, prop } from "../lib/state.svelte";

  let { onsettings }: { onsettings: () => void } = $props();

  const connected = $derived(app.snapshot.status === "connected");
  const mode = $derived(prop("program"));
  const battery = $derived(prop("battery"));
  const level = $derived(battery?.value ?? -1);
</script>

<header>
  <span class="dot" class:on={connected} aria-hidden="true"></span>
  <div class="who">
    <strong>{connected ? app.snapshot.model : "AlphaControl"}</strong>
    <span title={connected ? app.snapshot.link : ""}>
      {connected ? (app.snapshot.demo ? "Demo camera" : "Connected, live view off") : "No camera"}
    </span>
  </div>

  {#if connected && mode}
    <span class="badge" title="Shooting mode, set with the camera's dial">{mode.text}</span>
  {/if}

  {#if connected && battery && level >= 0}
    <span class="battery tabular" class:low={level <= 15} title="Camera battery">
      <svg width="22" height="12" viewBox="0 0 22 12" aria-hidden="true">
        <rect x="0.75" y="0.75" width="18.5" height="10.5" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.5" />
        <rect x="20" y="3.5" width="2" height="5" rx="1" fill="currentColor" />
        <rect x="2.5" y="2.5" width={Math.max(1, (15 * level) / 100)} height="7" rx="1" fill="currentColor" />
      </svg>
      {battery.text}
    </span>
  {/if}

  <button class="quiet gear" onclick={onsettings} aria-label="Settings" title="Settings">
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h0a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h0a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v0a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
    </svg>
  </button>
</header>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 8px 10px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
  }

  .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--faint);
    flex: none;
  }

  .dot.on {
    background: var(--ok);
    box-shadow: 0 0 0 3px rgb(62 207 142 / 0.18);
  }

  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .who strong {
    font-size: 15px;
    font-weight: 600;
  }

  .who span {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .badge {
    font-size: 12px;
    font-weight: 600;
    padding: 3px 8px;
    border-radius: 999px;
    background: var(--raised);
    border: 1px solid var(--line);
    white-space: nowrap;
  }

  .battery {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--muted);
  }

  .battery.low {
    color: var(--danger);
  }

  .gear {
    padding: 7px;
    display: inline-flex;
  }
</style>

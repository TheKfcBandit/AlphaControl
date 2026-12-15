<script lang="ts">
  import { app, button, has, prop, takeStill, toggleRecording } from "../lib/state.svelte";

  const recording = $derived(prop("recstate")?.value === 1);
  const aeLocked = $derived(prop("ael")?.value === 2);

  async function toggleAeLock() {
    await button("aelbutton", true);
    await button("aelbutton", false);
  }
</script>

<footer>
  {#if has("moviebutton")}
    <button class="record" class:recording disabled={app.working !== null} onclick={toggleRecording}>
      <span class="lamp" aria-hidden="true"></span>
      {recording ? "Stop recording" : "Record"}
    </button>
  {/if}
  {#if has("s2")}
    <button disabled={app.working !== null} onclick={takeStill}>
      {app.working === "still" ? "Taking…" : "Take still"}
    </button>
  {/if}
  {#if has("aelbutton")}
    <button class:active={aeLocked} aria-pressed={aeLocked} title="Lock the exposure" onclick={toggleAeLock}>
      AE lock
    </button>
  {/if}
</footer>

<style>
  footer {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
    background: var(--panel);
  }

  footer button {
    flex: 1;
    padding: 9px 10px;
    white-space: nowrap;
  }

  .record {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    font-weight: 600;
  }

  .lamp {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--danger);
  }

  .record.recording {
    background: var(--danger);
    border-color: var(--danger);
    color: #fff;
  }

  .record.recording .lamp {
    background: #fff;
    border-radius: 2px;
    animation: pulse 1.2s ease-in-out infinite;
  }

  .active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }

  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
</style>

<script lang="ts">
  import { DEMO_ID } from "../lib/api";
  import { app, connect } from "../lib/state.svelte";

  const searching = $derived(app.settings?.autoConnect ?? true);
</script>

<main>
  <div class="lens" aria-hidden="true"><span></span></div>
  <h1>No camera connected</h1>
  <p class="lead">
    {searching ? "Looking for your camera. It will connect by itself when it is ready." : "Automatic connection is off."}
  </p>

  {#if app.snapshot.error}
    <p class="error" role="alert">{app.snapshot.error}</p>
  {/if}

  <ol>
    <li>Plug the camera into this computer with a USB cable and switch it on.</li>
    <li>On the camera, set <strong>MENU &rsaquo; Setup &rsaquo; USB Connection</strong> to <strong>PC Remote</strong>.</li>
    <li>Close Imaging Edge Remote if it is running. Only one program can control the camera at a time.</li>
  </ol>

  <div class="buttons">
    <button class="primary" disabled={app.working !== null} onclick={() => connect()}>
      {app.working === "connect" ? "Connecting…" : "Connect now"}
    </button>
    <button disabled={app.working !== null} onclick={() => connect(DEMO_ID)}>Try the demo camera</button>
  </div>
</main>

<style>
  main {
    flex: 1;
    overflow-y: auto;
    padding: 28px 24px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    text-align: center;
  }

  .lens {
    width: 72px;
    height: 72px;
    border-radius: 50%;
    border: 5px solid var(--line);
    display: grid;
    place-items: center;
    margin-top: 12px;
  }

  .lens span {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: 5px solid var(--faint);
  }

  h1 {
    font-size: 19px;
    font-weight: 600;
  }

  .lead {
    color: var(--muted);
    max-width: 320px;
  }

  .error {
    background: rgb(255 82 71 / 0.12);
    border: 1px solid rgb(255 82 71 / 0.45);
    border-radius: var(--radius-small);
    padding: 9px 12px;
    text-align: left;
    user-select: text;
    -webkit-user-select: text;
  }

  ol {
    text-align: left;
    color: var(--muted);
    margin: 4px 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 340px;
  }

  ol strong {
    color: var(--text);
    font-weight: 600;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 6px;
  }
</style>

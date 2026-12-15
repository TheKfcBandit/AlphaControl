<script lang="ts">
  import { onMount } from "svelte";
  import { app, prop, start } from "./lib/state.svelte";
  import Header from "./components/Header.svelte";
  import ExposureTile from "./components/ExposureTile.svelte";
  import Field from "./components/Field.svelte";
  import Focus from "./components/Focus.svelte";
  import Presets from "./components/Presets.svelte";
  import Actions from "./components/Actions.svelte";
  import AllSettings from "./components/AllSettings.svelte";
  import Disconnected from "./components/Disconnected.svelte";
  import SettingsSheet from "./components/SettingsSheet.svelte";
  import Toasts from "./components/Toasts.svelte";

  let settingsOpen = $state(false);

  // Settings with a place of their own; everything else the camera reports
  // is listed under "All settings".
  const TILES = [
    ["shutter", "Shutter"],
    ["fnumber", "Aperture"],
    ["iso", "ISO"],
    ["expcomp", "EV"],
  ] as const;
  const COLOUR = ["wb", "colortemp", "wbshiftab", "wbshiftgm", "pictureeffect"];
  const LOOK = ["metering", "dro"];
  const PLACED = new Set([
    ...TILES.map(([key]) => key),
    ...COLOUR,
    ...LOOK,
    "focusmode",
    "focusarea",
    "focusstatus",
    "program",
    "battery",
    "recstate",
  ]);

  const connected = $derived(app.snapshot.status === "connected");
  const present = (keys: string[]) => keys.map(prop).filter((p) => p !== undefined);

  onMount(start);
</script>

{#if app.ready}
  <Header onsettings={() => (settingsOpen = true)} />
  {#if connected}
    <main>
      <div class="tiles">
        {#each TILES as [key, label] (key)}
          <ExposureTile p={prop(key)} {label} />
        {/each}
      </div>

      {#if present(LOOK).length}
        <section class="card">
          {#each present(LOOK) as p (p.code)}
            <Field {p} />
          {/each}
        </section>
      {/if}

      {#if present(COLOUR).length}
        <section class="card">
          <h2>Colour</h2>
          {#each present(COLOUR) as p (p.code)}
            <Field {p} />
          {/each}
        </section>
      {/if}

      <Focus />
      <Presets />
      <AllSettings placed={PLACED} />
    </main>
    <Actions />
  {:else}
    <Disconnected />
  {/if}
{/if}

{#if settingsOpen}
  <SettingsSheet onclose={() => (settingsOpen = false)} />
{/if}
<Toasts />

<style>
  main {
    flex: 1;
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }

  @media (max-width: 400px) {
    .tiles {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>

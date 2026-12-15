<script lang="ts">
  import { app, applyPreset, deletePreset, savePreset } from "../lib/state.svelte";

  let naming = $state(false);
  let name = $state("");
  let confirming = $state<string | null>(null);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (await savePreset(name)) {
      name = "";
      naming = false;
    }
  }

  function summary(values: { label: string }[]) {
    return values.map((v) => v.label).join(" · ");
  }
</script>

<section class="card">
  <h2>Presets</h2>
  {#if app.presets.length === 0 && !naming}
    <p class="empty">Save the current look and bring it back with one click.</p>
  {/if}

  {#if app.presets.length}
    <ul>
      {#each app.presets as preset (preset.name)}
        <li>
          <button
            class="apply"
            title={summary(preset.values)}
            disabled={app.working !== null}
            onclick={() => applyPreset(preset.name)}
          >
            {app.working === `preset:${preset.name}` ? "Applying…" : preset.name}
          </button>
          {#if confirming === preset.name}
            <button class="delete confirm" onclick={() => ((confirming = null), deletePreset(preset.name))}>
              Delete
            </button>
          {:else}
            <button
              class="delete quiet"
              aria-label="Delete preset {preset.name}"
              title="Delete"
              onclick={() => (confirming = preset.name)}
              onblur={() => (confirming = null)}
            >
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#if naming}
    <form onsubmit={save}>
      <!-- svelte-ignore a11y_autofocus -->
      <input type="text" bind:value={name} placeholder="Preset name" maxlength="40" autofocus aria-label="Preset name" />
      <button class="primary" type="submit" disabled={!name.trim() || app.working !== null}>Save</button>
      <button type="button" class="quiet" onclick={() => ((naming = false), (name = ""))}>Cancel</button>
    </form>
  {:else}
    <button class="add" onclick={() => (naming = true)}>Save current settings as a preset</button>
  {/if}
</section>

<style>
  .empty {
    color: var(--muted);
    font-size: 13px;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  li {
    display: inline-flex;
    max-width: 100%;
  }

  .apply {
    border-radius: var(--radius-small) 0 0 var(--radius-small);
    border-right: none;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .delete {
    border: 1px solid var(--line);
    border-radius: 0 var(--radius-small) var(--radius-small) 0;
    background: var(--raised);
    padding: 7px 9px;
    display: inline-flex;
    align-items: center;
  }

  .delete.confirm {
    background: var(--danger);
    border-color: var(--danger);
    color: #fff;
    font-weight: 600;
  }

  form {
    display: flex;
    gap: 8px;
  }

  form input {
    flex: 1;
  }

  .add {
    align-self: flex-start;
  }
</style>

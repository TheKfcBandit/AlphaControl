<script lang="ts">
  import type { Property } from "../lib/api";
  import { app, nudge, setValue } from "../lib/state.svelte";

  let { p, label }: { p: Property | undefined; label: string } = $props();

  const busy = $derived(p ? !!app.busy[p.code] : false);
  const usable = $derived(!!p && p.enabled);
  // The camera may write a value differently from our list (30/1 vs
  // 300/10), so match the picker on what is shown.
  const selected = $derived(p?.options.find((o) => o.label === p.text)?.value ?? p?.value ?? null);
  const hint = $derived(
    !p
      ? "This camera does not report this setting"
      : usable
        ? `Choose ${label.toLowerCase()}`
        : "Set by the camera in its current mode",
  );
</script>

<div class="tile" class:locked={!usable} class:busy title={hint}>
  <span class="label">{label}</span>
  <div class="value tabular">
    <span>{p?.text ?? "--"}</span>
    {#if p && usable && p.options.length}
      <select
        aria-label={label}
        value={selected}
        disabled={busy}
        onchange={(e) => setValue(p, Number(e.currentTarget.value))}
      >
        {#each p.options as o (o.value)}
          <option value={o.value}>{o.label}</option>
        {/each}
      </select>
    {/if}
  </div>
  <div class="steps">
    <button aria-label="{label}: previous" disabled={!usable || busy} onclick={() => p && nudge(p, -1)}>
      <svg width="8" height="12" viewBox="0 0 8 12" aria-hidden="true"><path d="M6.5 1L1.5 6l5 5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
    </button>
    <button aria-label="{label}: next" disabled={!usable || busy} onclick={() => p && nudge(p, 1)}>
      <svg width="8" height="12" viewBox="0 0 8 12" aria-hidden="true"><path d="M1.5 1l5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
    </button>
  </div>
</div>

<style>
  .tile {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 10px 8px 8px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
    min-width: 0;
  }

  .label {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    text-align: center;
  }

  .value {
    position: relative;
    text-align: center;
    font-size: 21px;
    font-weight: 600;
    line-height: 1.5;
    border-radius: var(--radius-small);
    white-space: nowrap;
    transition: opacity 0.15s;
  }

  .tile:not(.locked) .value:hover {
    background: var(--raised);
  }

  /* The native picker sits invisibly over the value, so clicking the
     number opens the full list. */
  .value select {
    position: absolute;
    inset: 0;
    width: 100%;
    opacity: 0;
    padding: 0;
    font-size: 14px;
  }

  .busy .value {
    opacity: 0.45;
  }

  .locked .value {
    color: var(--faint);
  }

  .steps {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }

  .steps button {
    padding: 6px 0;
    display: inline-flex;
    justify-content: center;
    align-items: center;
  }
</style>

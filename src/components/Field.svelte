<script lang="ts">
  import type { Property } from "../lib/api";
  import { app, setValue } from "../lib/state.svelte";

  let { p }: { p: Property } = $props();

  const busy = $derived(!!app.busy[p.code]);
  const locked = $derived(p.writable && !p.enabled);
  // While a slider is being dragged we show where it is, not where the
  // camera is; the camera is told once on release.
  let dragging = $state<number | null>(null);

  function shift(value: number, positive: string, negative: string) {
    const offset = value - 192;
    if (offset === 0) return "0";
    return `${offset > 0 ? positive : negative}${Math.abs(offset) / 4}`;
  }

  function preview(value: number) {
    switch (p.key) {
      case "colortemp":
        return `${value} K`;
      case "wbshiftab":
        return shift(value, "A", "B");
      case "wbshiftgm":
        return shift(value, "G", "M");
      default:
        return String(value);
    }
  }

  async function commit(value: number) {
    await setValue(p, value);
    dragging = null;
  }
</script>

<label class="field" class:locked title={locked ? "Not available in the camera's current mode" : undefined}>
  <span class="name">{p.name}</span>
  {#if p.writable && p.options.length}
    <select
      value={p.value}
      disabled={locked || busy}
      onchange={(e) => setValue(p, Number(e.currentTarget.value))}
    >
      {#if !p.options.some((o) => o.value === p.value)}
        <option value={p.value}>{p.text}</option>
      {/if}
      {#each p.options as o (o.value)}
        <option value={o.value}>{o.label}</option>
      {/each}
    </select>
  {:else if p.writable && p.range}
    <span class="slider">
      <input
        type="range"
        min={p.range.min}
        max={p.range.max}
        step={p.range.step}
        value={dragging ?? p.value ?? p.range.min}
        disabled={locked || busy}
        oninput={(e) => (dragging = Number(e.currentTarget.value))}
        onchange={(e) => commit(Number(e.currentTarget.value))}
      />
      <output class="tabular">{dragging !== null ? preview(dragging) : p.text}</output>
    </span>
  {:else}
    <span class="readout tabular">{p.text}</span>
  {/if}
</label>

<style>
  .field {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
    align-items: center;
    gap: 10px;
    min-height: 32px;
  }

  .name {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .locked .name {
    color: var(--faint);
  }

  select {
    width: 100%;
  }

  .slider {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 58px;
    align-items: center;
    gap: 8px;
  }

  output,
  .readout {
    text-align: right;
    color: var(--muted);
  }

  .readout {
    padding-right: 2px;
  }
</style>

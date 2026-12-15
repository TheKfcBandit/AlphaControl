<script lang="ts">
  import { button, focusNudge, has, prop } from "../lib/state.svelte";
  import Field from "./Field.svelte";

  const mode = $derived(prop("focusmode"));
  const area = $derived(prop("focusarea"));
  const status = $derived(prop("focusstatus"));
  const focused = $derived(status?.value === 2 || status?.value === 6);

  let holding = $state(false);

  async function hold(down: boolean) {
    if (holding === down) return;
    holding = down;
    await button("s1", down);
  }

  // Keyboard and assistive clicks have no "release": press for a moment.
  async function tap(event: MouseEvent) {
    if (event.detail !== 0) return;
    await hold(true);
    setTimeout(() => hold(false), 1200);
  }

  const NUDGES = [
    { amount: -5, label: "Focus much nearer", arrows: 2, flip: true },
    { amount: -1, label: "Focus a little nearer", arrows: 1, flip: true },
    { amount: 1, label: "Focus a little farther", arrows: 1, flip: false },
    { amount: 5, label: "Focus much farther", arrows: 2, flip: false },
  ];
</script>

{#if mode || area || has("s1") || has("nearfar")}
  <section class="card">
    <h2>
      Focus
      {#if status && status.value !== 1}
        <span class="status" class:focused>{status.text}</span>
      {/if}
    </h2>
    {#if mode}<Field p={mode} />{/if}
    {#if area}<Field p={area} />{/if}

    {#if has("s1") || has("nearfar")}
      <div class="row">
        {#if has("s1")}
          <button
            class="hold"
            class:holding
            title="Hold to autofocus, like half-pressing the shutter"
            onpointerdown={() => hold(true)}
            onpointerup={() => hold(false)}
            onpointerleave={() => hold(false)}
            onpointercancel={() => hold(false)}
            onclick={tap}
          >
            Hold to focus
          </button>
        {/if}
        {#if has("nearfar")}
          <div class="manual" title="Manual focus. Works when the focus mode is MF or DMF.">
            <span>Near</span>
            {#each NUDGES as n (n.amount)}
              <button aria-label={n.label} onclick={() => focusNudge(n.amount)}>
                <svg width={n.arrows * 7 + 1} height="12" viewBox="0 0 {n.arrows * 7 + 1} 12" class:flip={n.flip} aria-hidden="true">
                  {#each Array(n.arrows) as _, i (i)}
                    <path d="M{1.5 + i * 7} 1l5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
                  {/each}
                </svg>
              </button>
            {/each}
            <span>Far</span>
          </div>
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .status {
    font-size: 11px;
    letter-spacing: 0;
    text-transform: none;
    color: var(--muted);
  }

  .status.focused {
    color: var(--ok);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .hold.holding {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }

  .manual {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--muted);
    font-size: 12px;
  }

  .manual button {
    padding: 8px 9px;
    display: inline-flex;
  }

  .flip {
    transform: scaleX(-1);
  }
</style>

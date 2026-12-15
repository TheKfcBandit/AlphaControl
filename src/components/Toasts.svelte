<script lang="ts">
  import { app, dismiss } from "../lib/state.svelte";
</script>

<div class="toasts" aria-live="polite">
  {#each app.toasts as toast (toast.id)}
    <button class="toast" class:error={toast.kind === "error"} onclick={() => dismiss(toast.id)}>
      {toast.text}
    </button>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    left: 12px;
    right: 12px;
    bottom: 68px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    pointer-events: none;
  }

  .toast {
    pointer-events: auto;
    text-align: left;
    background: #2a2f39;
    border: 1px solid #3a404c;
    border-radius: var(--radius-small);
    padding: 10px 12px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.45);
    overflow-wrap: anywhere;
  }

  .toast.error {
    background: #3a1f1f;
    border-color: rgb(255 82 71 / 0.6);
  }
</style>

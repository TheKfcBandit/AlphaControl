<script lang="ts">
  import type { Property } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import Field from "./Field.svelte";

  let { placed }: { placed: Set<string> } = $props();

  const GROUPS: [Property["group"], string][] = [
    ["exposure", "Exposure"],
    ["color", "Colour"],
    ["focus", "Focus"],
    ["image", "Stills"],
    ["status", "Status"],
    ["other", "Not yet named"],
  ];

  const groups = $derived(
    GROUPS.map(([group, title]) => ({
      title,
      items: app.snapshot.properties.filter((p) => p.group === group && !placed.has(p.key)),
    })).filter((g) => g.items.length),
  );
</script>

{#if groups.length}
  <details>
    <summary>All settings</summary>
    <div class="groups">
      {#each groups as group (group.title)}
        <section class="card">
          <h2>{group.title}</h2>
          {#each group.items as p (p.code)}
            <Field {p} />
          {/each}
        </section>
      {/each}
    </div>
  </details>
{/if}

<style>
  summary {
    cursor: pointer;
    color: var(--muted);
    padding: 6px 2px;
    font-weight: 600;
  }

  summary:hover {
    color: var(--text);
  }

  .groups {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-top: 8px;
  }
</style>

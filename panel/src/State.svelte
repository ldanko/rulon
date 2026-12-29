<script lang="ts">
  import type { Motion } from "./api";
  import { t } from "./i18n";

  const { value }: { value: "on" | "off" | Motion } = $props();

  /** All states of the same kind of device or channel */
  const all = $derived(
    value === "on" || value === "off"
      ? (["on", "off"] as const)
      : (["stopped", "opening", "closing"] as const),
  );
</script>

<!-- The hidden texts keep their place, so a change of the state moves nothing. -->
<span class="state">
  {#each all as one (one)}
    <span class={{ hidden: one !== value }}>{t(`state.${one}`)}</span>
  {/each}
</span>

<style>
  .state {
    display: grid;
    flex: none;
    justify-items: end;
    margin-inline-start: auto;
  }

  .state > span {
    grid-area: 1 / 1;
  }

  .hidden {
    visibility: hidden;
  }
</style>

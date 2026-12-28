<script lang="ts">
  import type { Switch } from "./api";
  import { t } from "./i18n";

  const { state }: { state: Switch } = $props();

  const text = $derived.by(() => {
    if (state.paused_until !== null) {
      return t("switch.paused", { time: state.paused_until * 1000 });
    }
    if (state.turns_off === null) return "";
    const { at, reason } = state.turns_off;
    return t(`switch.turnsOff.${reason}`, { time: at * 1000 });
  });
</script>

<!--
  The nearest time when a switch changes by itself. The line stays also when it is
  empty, so a change of the state moves nothing. It describes the button and is
  not a part of its name.
-->
{#if state.request_valid_minutes !== null || state.max_on_minutes !== null}
  <span class="times" id={`switch-times-${state.id}`} aria-hidden="true">
    {text}
  </span>
{/if}

<style>
  .times {
    grid-column: 1 / -1;
    min-height: 1lh;
    font-size: 0.875rem;
  }
</style>

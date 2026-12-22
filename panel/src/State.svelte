<script lang="ts">
  import { t } from "./i18n";

  const { on }: { on: boolean } = $props();
</script>

<!-- The hidden text keeps its place, so a change of the state moves nothing. -->
<span class="state">
  <span class={{ hidden: !on }}>{t("state.on")}</span>
  <span class={{ hidden: on }}>{t("state.off")}</span>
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

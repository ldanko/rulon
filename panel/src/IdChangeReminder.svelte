<script lang="ts">
  import { t } from "./i18n";

  interface Props {
    /** Identifier of the element, for `aria-describedby` */
    id: string;
    /** Saved identifier of the device */
    from: string;
    /** Identifier in the form */
    to: string;
    /**
     * Returns the default IDs of all entities that a device with the given
     * identifier has in Home Assistant, always in the same order.
     */
    entities: (deviceId: string) => string[];
    /** True if Home Assistant may count the energy of the device */
    hasPower: boolean;
  }

  const { id, from, to, entities, hasPower }: Props = $props();

  const renamed = $derived(entities(to));
</script>

<!--
  Reminds that Home Assistant keeps the history of a device only if its entities
  are renamed there first. Every form that changes an identifier shows it.
-->
{#if to !== "" && to !== from}
  <div {id}>
    <p>{t("idChange.renameFirst")}</p>
    <ul>
      {#each entities(from) as entity, index (entity)}
        <li><code>{entity}</code> → <code>{renamed[index]}</code></li>
      {/each}
    </ul>
    <p>{t("idChange.stayConnected")}</p>
    {#if hasPower}
      <p>{t("idChange.energy")}</p>
    {/if}
  </div>
{/if}

<style>
  p,
  ul {
    margin: 0;
  }

  ul {
    padding-inline-start: 1.25rem;
  }

  code {
    overflow-wrap: anywhere;
  }
</style>

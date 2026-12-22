<script lang="ts">
  import {
    followState,
    setInput,
    setLight,
    type Bit,
    type Light,
  } from "./api";
  import { t } from "./i18n";
  import LightForm from "./LightForm.svelte";

  let inputs = $state.raw<Bit[]>();
  let outputs = $state.raw<Bit[]>();
  let lights = $state.raw<Light[]>([]);
  let connected = $state(false);
  // Open form, with the light to edit or without it for a new one
  let form = $state.raw<{ light?: Light }>();
  // Name of the item whose last change failed
  let failed = $state<string>();

  // Lights without an area come last.
  const areas = $derived(
    [...new Set(lights.map((light) => light.area))].sort(
      (a, b) => Number(a === null) - Number(b === null),
    ),
  );

  async function send(name: string, change: () => Promise<void>) {
    failed = undefined;
    try {
      await change();
    } catch (error) {
      console.error(error);
      failed = name;
    }
  }

  $effect(() =>
    followState({
      onInputs(latest) {
        inputs = latest;
        connected = true;
      },
      onOutputs(latest) {
        outputs = latest;
        connected = true;
      },
      onLights(latest) {
        lights = latest;
        connected = true;
      },
      onLost() {
        connected = false;
      },
    }),
  );
</script>

{#snippet state(label: string | number, on: boolean)}
  <span>{label}</span>
  <span class="state">{on ? t("state.on") : t("state.off")}</span>
{/snippet}

{#snippet toggle(label: string | number, on: boolean, change: () => void)}
  <button
    class={["item", { on }]}
    aria-pressed={on}
    disabled={!connected}
    onclick={change}
  >
    {@render state(label, on)}
  </button>
{/snippet}

<header>
  <h1>{t("title")}</h1>
  <p role="status" class={{ lost: !connected }}>
    {#if connected}
      {t("connection.connected")}
    {:else if inputs}
      {t("connection.lost")}
    {:else}
      {t("connection.connecting")}
    {/if}
  </p>
  {#if failed !== undefined}
    <p role="alert">{t("state.failed", { name: failed })}</p>
  {/if}
</header>

{#if inputs && outputs}
  <main class={{ stale: !connected }}>
    {#each areas as area (area)}
      <h2>{area ?? t("light.noArea")}</h2>
      <ul class="lights">
        {#each lights.filter((light) => light.area === area) as light (light.id)}
          <li class="light">
            {@render toggle(light.name, light.on, () =>
              send(light.name, () => setLight(light.id, !light.on)),
            )}
            <button
              class="item edit"
              aria-label={t("light.editNamed", { name: light.name })}
              disabled={!connected}
              onclick={() => (form = { light })}
            >
              {t("light.edit")}
            </button>
          </li>
        {/each}
      </ul>
    {/each}
    <button
      class="item add"
      disabled={!connected}
      onclick={() => (form = {})}
    >
      {t("light.add")}
    </button>
    <h2>{t("io.inputs")}</h2>
    <ul>
      {#each inputs as value, number (number)}
        <li>
          {@render toggle(number, value === 1, () =>
            send(t("io.input", { number }), () =>
              setInput(number, value === 1 ? 0 : 1),
            ),
          )}
        </li>
      {/each}
    </ul>
    <h2>{t("io.outputs")}</h2>
    <ul>
      {#each outputs as value, number (number)}
        <li class={["item", { on: value === 1 }]}>
          {@render state(number, value === 1)}
        </li>
      {/each}
    </ul>
  </main>
  {#if form}
    <LightForm
      light={form.light}
      {lights}
      inputCount={inputs.length}
      outputCount={outputs.length}
      onclose={() => (form = undefined)}
    />
  {/if}
{/if}

<style>
  :global(:root) {
    color-scheme: light dark;
  }

  :global(body) {
    margin: 0 auto;
    max-width: 60rem;
    padding: 0 1rem 2rem;
    font-family: system-ui, sans-serif;
  }

  header {
    position: sticky;
    top: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 0 1rem;
    padding: 0.75rem 0;
    background: Canvas;
  }

  h1,
  p {
    margin: 0;
  }

  h1 {
    font-size: 1.25rem;
  }

  h2 {
    font-size: 1rem;
  }

  [role="alert"] {
    width: 100%;
  }

  .lost,
  [role="alert"] {
    font-weight: bold;
    color: light-dark(#b00020, #ff8a80);
  }

  .stale {
    opacity: 0.4;
  }

  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(6rem, 1fr));
    gap: 0.375rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .lights {
    grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
  }

  .light {
    display: flex;
    gap: 0.25rem;
  }

  .item {
    display: flex;
    gap: 0.5rem;
    justify-content: space-between;
    padding: 0.5rem 0.625rem;
    border-radius: 0.375rem;
    background: light-dark(#eee, #2a2a2a);
    font-variant-numeric: tabular-nums;
  }

  button {
    box-sizing: border-box;
    width: 100%;
    border: 0;
    font: inherit;
    text-align: start;
    color: inherit;
    cursor: pointer;
    touch-action: manipulation;
  }

  button:disabled {
    cursor: default;
  }

  .edit,
  .add {
    width: auto;
  }

  .add {
    margin-top: 0.75rem;
  }

  .on {
    background: light-dark(#ffd54f, #ffca28);
    color: #000;
  }

  .on .state {
    font-weight: bold;
  }
</style>

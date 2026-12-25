<script lang="ts">
  import {
    followState,
    setInput,
    setLight,
    type Bit,
    type IoModule,
    type Light,
  } from "./api";
  import { t } from "./i18n";
  import LightForm from "./LightForm.svelte";
  import Rail from "./Rail.svelte";
  import Settings from "./Settings.svelte";
  import State from "./State.svelte";

  let modules = $state.raw<IoModule[]>();
  let inputs = $state.raw<Bit[]>();
  let outputs = $state.raw<Bit[]>();
  let lights = $state.raw<Light[]>([]);
  let connected = $state(false);
  // Open form, with the light to edit or without it for a new one
  let form = $state.raw<{ light?: Light }>();
  let settingsOpen = $state(false);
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
      onModules(latest) {
        modules = latest;
        connected = true;
      },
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

<header>
  <h1>Rulon</h1>
  <p role="status" class={{ lost: !connected }}>
    {#if connected}
      {t("connection.connected")}
    {:else if inputs}
      {t("connection.lost")}
    {:else}
      {t("connection.connecting")}
    {/if}
  </p>
  <button class="item settings" onclick={() => (settingsOpen = true)}>
    {t("settings.title")}
  </button>
  {#if failed !== undefined}
    <p role="alert">{t("state.failed", { name: failed })}</p>
  {/if}
</header>

{#if settingsOpen}
  <Settings {connected} onclose={() => (settingsOpen = false)} />
{/if}

{#if modules && inputs && outputs}
  <main class={{ stale: !connected }}>
    {#each areas as area (area)}
      <h2>{area ?? t("light.noArea")}</h2>
      <ul class="lights">
        {#each lights.filter((light) => light.area === area) as light (light.id)}
          <li class="light">
            <button
              class={["item", { on: light.on, disabled: !light.enabled }]}
              aria-pressed={light.on}
              disabled={!connected || !light.enabled}
              onclick={() =>
                send(light.name, () => setLight(light.id, !light.on))}
            >
              <span>{light.name}</span>
              {#if light.enabled}
                <State on={light.on} />
              {:else}
                <span>{t("light.disabled")}</span>
              {/if}
            </button>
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
    <h2>{t("io.modules")}</h2>
    <Rail
      {modules}
      {inputs}
      {outputs}
      {lights}
      {connected}
      ontoggle={(number, value) =>
        send(t("io.input", { number }), () => setInput(number, value))}
      onedit={(light) => (form = { light })}
    />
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

  /* A long text wraps and leaves the button in its place. */
  [role="status"] {
    flex: 1;
    text-align: end;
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

  .lights {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
    gap: 0.375rem;
    margin: 0;
    padding: 0;
    list-style: none;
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

  .disabled {
    background: none;
    outline: 1px dashed light-dark(#7d8284, #8c9193);
    outline-offset: -1px;
  }

  .edit,
  .add,
  .settings {
    width: auto;
  }

  .add {
    margin-top: 0.75rem;
  }

  .on {
    background: light-dark(#ffd54f, #ffca28);
    color: #000;
  }
</style>

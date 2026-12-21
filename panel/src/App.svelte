<script lang="ts">
  import {
    followState,
    setInput,
    setLight,
    type Bit,
    type Light,
  } from "./api";

  let inputs = $state.raw<Bit[]>();
  let outputs = $state.raw<Bit[]>();
  let lights = $state.raw<Light[]>([]);
  let connected = $state(false);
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
  <span class="state">{on ? "wł." : "wył."}</span>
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
  <h1>Panel PFC200</h1>
  <p role="status" class={{ lost: !connected }}>
    {#if connected}
      Połączono
    {:else if inputs}
      Brak połączenia, stany nieaktualne
    {:else}
      Łączenie…
    {/if}
  </p>
  {#if failed !== undefined}
    <p role="alert">Nie udało się zmienić stanu: {failed}</p>
  {/if}
</header>

{#if inputs && outputs}
  <main class={{ stale: !connected }}>
    {#each areas as area (area)}
      <h2>{area ?? "Bez obszaru"}</h2>
      <ul class="lights">
        {#each lights.filter((light) => light.area === area) as light (light.id)}
          <li>
            {@render toggle(light.name, light.on, () =>
              send(light.name, () => setLight(light.id, !light.on)),
            )}
          </li>
        {/each}
      </ul>
    {/each}
    <h2>Wejścia</h2>
    <ul>
      {#each inputs as value, number (number)}
        <li>
          {@render toggle(number, value === 1, () =>
            send(`wejście ${number}`, () =>
              setInput(number, value === 1 ? 0 : 1),
            ),
          )}
        </li>
      {/each}
    </ul>
    <h2>Wyjścia</h2>
    <ul>
      {#each outputs as value, number (number)}
        <li class={["item", { on: value === 1 }]}>
          {@render state(number, value === 1)}
        </li>
      {/each}
    </ul>
  </main>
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

  .on {
    background: light-dark(#ffd54f, #ffca28);
    color: #000;
  }

  .on .state {
    font-weight: bold;
  }
</style>

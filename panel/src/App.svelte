<script lang="ts">
  import { followChannels, setInput, type Channel, type Channels } from "./api";

  let channels = $state.raw<Channels>();
  let connected = $state(false);

  $effect(() =>
    followChannels(
      (latest) => {
        channels = latest;
        connected = true;
      },
      () => (connected = false),
    ),
  );
</script>

{#snippet channel({ number, value }: Channel)}
  <span>{number}</span>
  <span class="state">{value ? "wł." : "wył."}</span>
{/snippet}

<header>
  <h1>Panel PFC200</h1>
  <p role="status" class={{ lost: !connected }}>
    {#if connected}
      Połączono
    {:else if channels}
      Brak połączenia, stany nieaktualne
    {:else}
      Łączenie…
    {/if}
  </p>
</header>

{#if channels}
  <main class={{ stale: !connected }}>
    <h2>Wejścia</h2>
    <ul>
      {#each channels.inputs as input (input.number)}
        <li>
          <button
            class={["channel", { on: input.value }]}
            aria-pressed={input.value}
            disabled={!connected}
            onclick={() => setInput(input.number, !input.value)}
          >
            {@render channel(input)}
          </button>
        </li>
      {/each}
    </ul>
    <h2>Wyjścia</h2>
    <ul>
      {#each channels.outputs as output (output.number)}
        <li class={["channel", { on: output.value }]}>
          {@render channel(output)}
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

  .lost {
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

  .channel {
    display: flex;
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

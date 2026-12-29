<script lang="ts">
  import {
    controlCover,
    followState,
    setInput,
    setLight,
    setSwitch,
    type Bit,
    type Cover,
    type Device,
    type DeviceClass,
    type IoModule,
    type Light,
    type Switch,
  } from "./api";
  import DeviceForm from "./DeviceForm.svelte";
  import { t } from "./i18n";
  import Rail from "./Rail.svelte";
  import Settings from "./Settings.svelte";
  import State from "./State.svelte";
  import SwitchTimes from "./SwitchTimes.svelte";

  let modules = $state.raw<IoModule[]>();
  let inputs = $state.raw<Bit[]>();
  let outputs = $state.raw<Bit[]>();
  let lights = $state.raw<Light[]>([]);
  let connected = $state(false);
  let switches = $state.raw<Switch[]>([]);
  let covers = $state.raw<Cover[]>([]);
  // Open form, with the device to edit or without it for a new one
  let form = $state.raw<{ class: DeviceClass; device?: Device }>();
  let settingsOpen = $state(false);
  // Name of the item whose last change failed
  let failed = $state<string>();

  const devices = $derived<Device[]>([
    ...lights,
    ...switches,
    ...covers,
  ]);
  // Devices without an area come last.
  const areas = $derived(
    [...new Set(devices.map((device) => device.area))].sort(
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

  function edit(device: Device) {
    form = { class: device.class, device };
  }

  function toggle(device: Light | Switch) {
    const { id, name, on } = device;
    if (device.class === "light") {
      send(name, () => setLight(id, !on));
      return;
    }
    const until = device.paused_until;
    if (
      until === null ||
      confirm(t("switch.confirmOverride", { name, time: until * 1000 }))
    ) {
      send(name, () => setSwitch(id, !on, until !== null));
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
      onSwitches(latest) {
        switches = latest;
        connected = true;
      },
      onCovers(latest) {
        covers = latest;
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
      <h2>{area ?? t("device.noArea")}</h2>
      <ul class="devices">
        {#each devices.filter((device) => device.area === area) as device (`${device.class}/${device.id}`)}
          <li class="device">
            {#if device.class === "cover"}
              <div
                class={[
                  "item",
                  "cover",
                  {
                    on: device.motion !== "stopped",
                    disabled: !device.enabled,
                  },
                ]}
                role="group"
                aria-label={device.name}
              >
                <span>{device.name}</span>
                {#if device.enabled}
                  <State value={device.motion} />
                {:else}
                  <span>{t("device.disabled")}</span>
                {/if}
                <div class="actions">
                  {#each ["open", "stop", "close"] as const as action (action)}
                    <button
                      disabled={!connected || !device.enabled}
                      onclick={() =>
                        send(device.name, () => controlCover(device.id, action))}
                    >
                      {t(`cover.${action}`)}
                    </button>
                  {/each}
                </div>
              </div>
            {:else}
              <button
                class={[
                  "item",
                  "toggle",
                  { on: device.on, disabled: !device.enabled },
                ]}
                aria-pressed={device.on}
                aria-describedby={device.class === "switch"
                  ? `switch-times-${device.id}`
                  : undefined}
                disabled={!connected || !device.enabled}
                onclick={() => toggle(device)}
              >
                <span>{device.name}</span>
                {#if device.enabled}
                  <State value={device.on ? "on" : "off"} />
                  {#if device.class === "switch"}
                    <SwitchTimes state={device} />
                  {/if}
                {:else}
                  <span>{t("device.disabled")}</span>
                {/if}
              </button>
            {/if}
            <button
              class="item edit"
              aria-label={t("device.editNamed", { name: device.name })}
              disabled={!connected}
              onclick={() => edit(device)}
            >
              {t("device.edit")}
            </button>
          </li>
        {/each}
      </ul>
    {/each}
    <div class="new">
      {#each ["light", "switch", "cover"] as const as deviceClass (deviceClass)}
        <button
          class="item add"
          disabled={!connected}
          onclick={() => (form = { class: deviceClass })}
        >
          {t(`${deviceClass}.add`)}
        </button>
      {/each}
    </div>
    <h2>{t("io.modules")}</h2>
    <Rail
      {modules}
      {inputs}
      {outputs}
      {devices}
      {connected}
      ontoggle={(number, value) =>
        send(t("io.input", { number }), () => setInput(number, value))}
      onedit={edit}
    />
  </main>
  {#if form}
    <DeviceForm
      deviceClass={form.class}
      device={form.device}
      {devices}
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

  .new {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .stale {
    opacity: 0.4;
  }

  .devices {
    display: grid;
    /* The longest text about the time of a switch fits in one line. */
    grid-template-columns: repeat(auto-fill, minmax(min(18.5rem, 100%), 1fr));
    gap: 0.375rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .device {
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

  /* The times of a switch and the buttons of a cover are in the second row. */
  .toggle,
  .cover {
    display: grid;
    grid-template-columns: 1fr auto;
    align-content: center;
    row-gap: 0;
  }

  .cover {
    flex: 1;
    min-width: 0;
  }

  .actions {
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 0.25rem;
    margin-top: 0.375rem;
  }

  .actions button {
    padding: 0.5rem 0.25rem;
    border-radius: 0.25rem;
    background: light-dark(#fff, #4b5052);
    text-align: center;
  }

  /* The highlight of a moving cover is light in both color schemes. */
  .on .actions button {
    background: #fff;
  }

  .disabled .actions {
    opacity: 0.5;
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

<script lang="ts">
  import type { Bit, Channels, Device, IoModule } from "./api";
  import { inputsOf, outputsOf, type UsedChannel } from "./channels";
  import { t } from "./i18n";
  import State from "./State.svelte";

  interface Props {
    modules: IoModule[];
    inputs: Bit[];
    outputs: Bit[];
    devices: Device[];
    connected: boolean;
    ontoggle: (input: number, value: Bit) => void;
    onedit: (device: Device) => void;
  }

  const {
    modules,
    inputs,
    outputs,
    devices,
    connected,
    ontoggle,
    onedit,
  }: Props = $props();

  // Position of the module with visible details
  let selected = $state<number>();
  const module = $derived(
    modules.find(({ position }) => position === selected),
  );

  function numbers({ first, count }: Channels): number[] {
    return Array.from({ length: count }, (_, index) => first + index);
  }

  /** Numbers of the first and the last channel */
  function range({ first, count }: Channels): string {
    return count === 1 ? `${first}` : `${first}–${first + count - 1}`;
  }

  function summary({ inputs, outputs }: IoModule): string {
    const counts = [
      inputs && t("io.inputCount", { count: inputs.count }),
      outputs && t("io.outputCount", { count: outputs.count }),
    ];
    return counts.filter((text) => text !== null).join(", ") || t("io.noChannels");
  }

  /** Name of a device, with the direction if the channel has one */
  function fullName({ area, name }: Device, { direction }: UsedChannel): string {
    const device = area ? `${area}, ${name}` : name;
    return direction ? `${device} (${t(`state.${direction}`)})` : device;
  }

  /** Finds the devices that use a channel. */
  function usersOf(
    channel: number,
    channelsOf: (device: Device) => UsedChannel[],
  ) {
    return devices.flatMap((device) =>
      channelsOf(device)
        .filter(({ number }) => number === channel)
        .map((used) => ({ device, name: fullName(device, used) })),
    );
  }
</script>

{#snippet leds(kind: "input" | "output", channels: Channels, values: Bit[])}
  <span class={["kind", kind]}>
    {kind === "input" ? t("io.digitalInput") : t("io.digitalOutput")}
  </span>
  <span class="leds">
    {#each numbers(channels) as number (number)}
      <span class={["led", { on: values[number] === 1 }]}></span>
    {/each}
  </span>
  <span class="range">{range(channels)}</span>
{/snippet}

{#snippet channel(index: number, on: boolean, label: string)}
  <span class="index">{index + 1}</span>
  <span class={["led", { on }]}></span>
  <span>{label}</span>
  <State value={on ? "on" : "off"} />
{/snippet}

{#snippet users(users: { device: Device; name: string }[])}
  {#each users as { device, name } (`${device.class}/${device.id}`)}
    <button
      class="device"
      aria-label={t("device.editNamed", { name })}
      disabled={!connected}
      onclick={() => onedit(device)}
    >
      {name}
      {#if !device.enabled}({t("device.disabled")}){/if}
    </button>
  {:else}
    <span class="free">{t("io.free")}</span>
  {/each}
{/snippet}

<ol class="rail">
  {#each modules as module (module.position)}
    <li>
      <button
        class="module"
        aria-label={`${t("io.module", { position: module.position })}, ${summary(module)}`}
        aria-pressed={module.position === selected}
        onclick={() =>
          (selected =
            module.position === selected ? undefined : module.position)}
      >
        <span class="position">{module.position}</span>
        {#if module.inputs}
          {@render leds("input", module.inputs, inputs)}
        {/if}
        {#if module.outputs}
          {@render leds("output", module.outputs, outputs)}
        {/if}
      </button>
    </li>
  {/each}
</ol>

{#if module}
  <section aria-labelledby="module-title">
    <h3 id="module-title">
      {t("io.module", { position: module.position })}
      <span class="summary">{summary(module)}</span>
      <span class="summary">
        {t("io.typeCode", { code: module.type_code })}
      </span>
    </h3>
    {#if module.inputs}
      <ol class="channels">
        {#each numbers(module.inputs) as number, index (number)}
          {const on = $derived(inputs[number] === 1)}
          <li>
            <button
              class="channel"
              aria-pressed={on}
              disabled={!connected}
              onclick={() => ontoggle(number, on ? 0 : 1)}
            >
              {@render channel(index, on, t("io.input", { number }))}
            </button>
            {@render users(usersOf(number, inputsOf))}
          </li>
        {/each}
      </ol>
    {/if}
    {#if module.outputs}
      <ol class="channels">
        {#each numbers(module.outputs) as number, index (number)}
          <li>
            <div class="channel">
              {@render channel(
                index,
                outputs[number] === 1,
                t("io.output", { number }),
              )}
            </div>
            {@render users(usersOf(number, outputsOf))}
          </li>
        {/each}
      </ol>
    {/if}
  </section>
{:else}
  <p class="hint">{t("io.chooseModule")}</p>
{/if}

<style>
  ol,
  h3,
  p {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  button {
    border: 0;
    font: inherit;
    color: inherit;
    text-align: start;
    cursor: pointer;
    touch-action: manipulation;
  }

  button:disabled {
    cursor: default;
  }

  /* Modules touch each other, as on a DIN rail. */
  .rail {
    display: flex;
    flex-wrap: wrap;
    row-gap: 0.75rem;
  }

  .rail > li {
    width: 2.375rem;
  }

  @media (max-width: 40rem) {
    .rail > li {
      width: 12.5%;
    }
  }

  .module {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.375rem;
    width: 100%;
    height: 100%;
    padding: 0.375rem 0;
    border: 1px solid light-dark(#a9adaf, #55595b);
    margin-inline-end: -1px;
    background: light-dark(#e3e6e5, #323637);
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
  }

  .module[aria-pressed="true"] {
    background: light-dark(#fff, #4b5052);
    box-shadow: inset 0 -0.25rem light-dark(#1f2324, #f2f4f4);
  }

  .position {
    font-size: 0.875rem;
    font-weight: bold;
  }

  .kind {
    align-self: stretch;
    text-align: center;
    font-weight: bold;
    color: #000;
  }

  /* Colors of the markers on WAGO modules */
  .kind.input {
    background: #f4c400;
  }

  .kind.output {
    background: #e8574a;
  }

  /* Odd channels are on the left and even ones on the right, as on a module. */
  .leds {
    display: grid;
    grid-template-columns: repeat(2, auto);
    /* A module with fewer channels keeps the height of the others. */
    grid-template-rows: repeat(4, auto);
    gap: 0.3125rem;
    min-height: 3.4375rem;
    align-content: start;
  }

  .led {
    box-sizing: border-box;
    flex: none;
    width: 0.625rem;
    height: 0.625rem;
    border: 1px solid light-dark(#7d8284, #8c9193);
    border-radius: 50%;
    background: light-dark(#c3c8c8, #1c1f20);
  }

  .led.on {
    border-color: light-dark(#0b6b1f, #b6ffc3);
    background: light-dark(#18b83c, #3ee765);
    box-shadow: 0 0 0.375rem light-dark(#18b83c, #3ee765);
  }

  section,
  .hint {
    margin-top: 1rem;
  }

  h3 {
    margin-bottom: 0.5rem;
    font-size: 1rem;
  }

  .summary {
    margin-inline-start: 0.5rem;
    font-weight: normal;
  }

  .channels {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.375rem;
  }

  .channels > li {
    padding: 0.25rem;
    background: light-dark(#e3e6e5, #323637);
  }

  .channel {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    width: 100%;
    min-height: 2.25rem;
    padding: 0.25rem 0.375rem;
    background: none;
    font-variant-numeric: tabular-nums;
  }

  button.channel {
    background: light-dark(#fff, #4b5052);
  }

  @media (max-width: 40rem) {
    .channel {
      gap: 0.375rem;
      font-size: 0.875rem;
    }
  }

  .index {
    min-width: 1ch;
    font-weight: bold;
  }

  .device,
  .free {
    display: block;
    padding: 0.375rem;
    overflow-wrap: anywhere;
  }

  .device {
    width: 100%;
    background: none;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }

  .free {
    color: light-dark(#5c6163, #a9aeb0);
  }
</style>

<script lang="ts">
  import { tick } from "svelte";
  import {
    addDevice,
    deleteDevice,
    InvalidSetting,
    MAX_SWITCH_MINUTES,
    updateDevice,
    type Configs,
    type Device,
    type DeviceClass,
    type DeviceConfig,
    type SingleOutputConfig,
  } from "./api";
  import { inputsOf, outputsOf, type UsedChannel } from "./channels";
  import { t } from "./i18n";
  import IdChangeReminder from "./IdChangeReminder.svelte";

  interface Props {
    deviceClass: DeviceClass;
    /** The device to edit. Without it the form adds a new one. */
    device?: Device;
    /** Devices of all classes */
    devices: Device[];
    inputCount: number;
    outputCount: number;
    onclose: () => void;
  }

  const {
    deviceClass,
    device,
    devices,
    inputCount,
    outputCount,
    onclose,
  }: Props = $props();

  // The fields start with the values from the moment of opening. Later changes
  // of the state must not overwrite what the user is typing.
  // svelte-ignore state_referenced_locally
  const edited = device;
  const editedLight = edited?.class === "light" ? edited : undefined;
  const editedSwitch = edited?.class === "switch" ? edited : undefined;
  const editedCover = edited?.class === "cover" ? edited : undefined;
  const editedSingle = editedLight ?? editedSwitch;
  const hasPower = editedSingle?.power_watts != null;
  let name = $state(edited?.name ?? "");
  let area = $state(edited?.area ?? "");
  let enabled = $state(edited?.enabled ?? true);
  let note = $state(edited?.note ?? "");
  // Only for lights and switches
  let output = $state(editedSingle?.output);
  let power = $state(editedSingle?.power_watts ?? null);
  let multiplier = $state(editedSingle?.power_multiplier ?? null);
  // Only for lights
  let input = $state(editedLight?.input ?? null);
  let maxOutage = $state(editedLight?.max_outage_minutes ?? null);
  // Only for switches
  let requestValid = $state(editedSwitch?.request_valid_minutes ?? null);
  let maxOn = $state(editedSwitch?.max_on_minutes ?? null);
  let pause = $state(editedSwitch?.pause_minutes ?? null);
  // Only for covers. A new cover has no suggested times, because they depend on
  // its drive.
  let outputOpen = $state(editedCover?.output_open);
  let outputClose = $state(editedCover?.output_close);
  let travelOpen = $state(editedCover?.travel_open_seconds ?? null);
  let travelClose = $state(editedCover?.travel_close_seconds ?? null);
  let travelMargin = $state(editedCover?.travel_margin_seconds ?? null);
  let directionPause = $state(editedCover?.direction_pause_ms ?? null);
  let inputOpen = $state(editedCover?.input_open ?? null);
  let inputClose = $state(editedCover?.input_close ?? null);
  let hold = $state(editedCover?.hold_ms ?? null);
  let tiltOpen = $state(editedCover?.tilt_open_seconds ?? null);
  let tiltClose = $state(editedCover?.tilt_close_seconds ?? null);
  // Undefined until the user changes the suggested identifier
  let typedId = $state(edited?.id);

  let saving = $state(false);
  let invalid = $state<InvalidSetting>();
  let failure = $state<string>();
  let form: HTMLFormElement;

  const id = $derived(typedId ?? suggestId(area, name));
  // The buttons of a cover and their time work only together.
  const hasButtons = $derived(
    inputOpen != null || inputClose != null || hold != null,
  );
  const areas = $derived(
    [...new Set(devices.map((other) => other.area))].filter(
      (other) => other !== null,
    ),
  );

  /** Describes a problem reported by the server. */
  function describe({ field, code, message }: InvalidSetting): string {
    // The server may report a problem that has no text here. Its own message
    // is then better than nothing.
    const key = `problem.${field}.${code}` as "problem.id.invalid";
    return t(key, { defaultValue: message, max: MAX_SWITCH_MINUTES });
  }

  /** Builds an identifier from the area and the name, like Home Assistant. */
  function suggestId(...parts: string[]): string {
    return parts
      .join(" ")
      .toLowerCase()
      .replaceAll("ł", "l")
      .normalize("NFD")
      .replace(/\p{Diacritic}/gu, "")
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_|_$/g, "");
  }

  /** Links a field with the message about its problem. */
  function status(field: string) {
    return invalid?.field === field
      ? { "aria-invalid": true, "aria-describedby": "device-problem" }
      : {};
  }

  /** Default IDs of the entities that the device has in Home Assistant */
  function entities(id: string): string[] {
    const device = `${deviceClass}.${id}`;
    return hasPower
      ? [device, `sensor.${deviceClass}_${id}_power`]
      : [device];
  }

  /** Expands the part of the form with a field that the browser rejects. */
  function reveal({ target }: Event) {
    const part = (target as Element).closest("details");
    if (part) part.open = true;
  }

  /** Moves to the field rejected by the server, which may be out of sight. */
  async function showProblem() {
    await tick();
    const field = form.querySelector<HTMLElement>("[aria-invalid]");
    const part = field?.closest("details");
    if (part) part.open = true;
    field?.focus();
  }

  /** Names the other devices that use a channel. */
  function owners(
    channel: number,
    channelsOf: (device: Device) => UsedChannel[],
  ): string {
    return devices
      .filter(
        (other) =>
          channelsOf(other).some(({ number }) => number === channel) &&
          !(other.class === edited?.class && other.id === edited.id),
      )
      .map((other) => (other.area ? `${other.area}, ${other.name}` : other.name))
      .join("; ");
  }

  async function run(change: () => Promise<void>) {
    saving = true;
    invalid = undefined;
    failure = undefined;
    try {
      await change();
      onclose();
    } catch (error) {
      console.error(error);
      if (error instanceof InvalidSetting) {
        invalid = error;
        await showProblem();
      } else {
        failure = t("form.failed");
      }
    } finally {
      saving = false;
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    // Empty fields may also be undefined.
    const common: DeviceConfig = {
      id,
      name: name.trim(),
      area: area.trim() || null,
      enabled,
      note: note.trim() || null,
    };
    if (deviceClass === "cover") {
      saveCover(common);
      return;
    }
    if (output === undefined) return;
    const single: SingleOutputConfig = {
      ...common,
      output,
      power_watts: power ?? null,
      power_multiplier: multiplier ?? null,
    };
    if (deviceClass === "light") {
      send("light", { ...single, input, max_outage_minutes: maxOutage ?? null });
    } else {
      send("switch", {
        ...single,
        request_valid_minutes: requestValid ?? null,
        max_on_minutes: maxOn ?? null,
        pause_minutes: pause ?? null,
      });
    }
  }

  function saveCover(common: DeviceConfig) {
    // The browser requires these fields.
    if (
      outputOpen === undefined ||
      outputClose === undefined ||
      travelOpen == null ||
      travelClose == null ||
      travelMargin == null ||
      directionPause == null
    ) {
      return;
    }
    send("cover", {
      ...common,
      output_open: outputOpen,
      output_close: outputClose,
      travel_open_seconds: travelOpen,
      travel_close_seconds: travelClose,
      travel_margin_seconds: travelMargin,
      tilt_open_seconds: tiltOpen ?? null,
      tilt_close_seconds: tiltClose ?? null,
      input_open: inputOpen,
      input_close: inputClose,
      hold_ms: hold ?? null,
      direction_pause_ms: directionPause,
    });
  }

  function send<C extends DeviceClass>(deviceClass: C, config: Configs[C]) {
    if (!edited) {
      run(() => addDevice(deviceClass, config));
    } else if (
      edited.id === id ||
      confirm(t("idChange.confirm", { from: edited.id, to: id }))
    ) {
      run(() => updateDevice(deviceClass, edited.id, config));
    }
  }

  function remove({ id, name }: Device) {
    if (confirm(t(`${deviceClass}.confirmDelete`, { name }))) {
      run(() => deleteDevice(deviceClass, id));
    }
  }

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

{#snippet problem(field: string)}
  {#if invalid?.field === field}
    <p class="problem" id="device-problem" role="alert">
      {describe(invalid)}
    </p>
  {/if}
{/snippet}

{#snippet outputOptions()}
  <option value={undefined} disabled>{t("form.choose")}</option>
  {#each { length: outputCount }, number}
    {const owner = $derived(owners(number, outputsOf))}
    <option value={number} disabled={owner !== ""}>
      {owner ? t("form.outputTaken", { number, owner }) : number}
    </option>
  {/each}
{/snippet}

{#snippet inputOptions()}
  <option value={null}>{t("form.none")}</option>
  {#each { length: inputCount }, number}
    {const owner = $derived(owners(number, inputsOf))}
    <option value={number}>{number}{owner && ` – ${owner}`}</option>
  {/each}
{/snippet}

<!-- The form stays open while saving to show the result. -->
<dialog
  {@attach open}
  closedby={saving ? "none" : "closerequest"}
  oncancel={(event) => {
    if (saving) event.preventDefault();
  }}
  {onclose}
  aria-labelledby="device-form-title"
>
  <form bind:this={form} onsubmit={save} oninvalidcapture={reveal}>
    <h2 id="device-form-title">
      {t(`${deviceClass}.${edited ? "editing" : "new"}`)}
    </h2>

    <div>
      <label>
        {t("form.name")}
        <input
          bind:value={name}
          required
          autocomplete="off"
          {...status("name")}
        />
      </label>
      {@render problem("name")}
    </div>
    <div>
      <label>
        {t("form.area")}
        <input
          bind:value={area}
          list="areas"
          autocomplete="off"
          {...status("area")}
        />
      </label>
      {@render problem("area")}
    </div>
    <datalist id="areas">
      {#each areas as area (area)}
        <option value={area}></option>
      {/each}
    </datalist>
    {#if deviceClass === "cover"}
      <div>
        <div class="pair">
          <label>
            {t("form.outputOpen")}
            <select
              bind:value={outputOpen}
              required
              {...status("output_open")}
            >
              {@render outputOptions()}
            </select>
          </label>
          <label>
            {t("form.outputClose")}
            <select
              bind:value={outputClose}
              required
              {...status("output_close")}
            >
              {@render outputOptions()}
            </select>
          </label>
        </div>
        {@render problem("output_open")}
        {@render problem("output_close")}
      </div>
      <div>
        <div class="pair">
          <label>
            {t("form.travelOpen")}
            <input
              type="number"
              min="0"
              step="any"
              required
              bind:value={travelOpen}
              aria-describedby="cover-travel-hint"
              {...status("travel_open_seconds")}
            />
          </label>
          <label>
            {t("form.travelClose")}
            <input
              type="number"
              min="0"
              step="any"
              required
              bind:value={travelClose}
              aria-describedby="cover-travel-hint"
              {...status("travel_close_seconds")}
            />
          </label>
        </div>
        {@render problem("travel_open_seconds")}
        {@render problem("travel_close_seconds")}
        <p id="cover-travel-hint">{t("form.travelHint")}</p>
      </div>
      <div>
        <label>
          {t("form.travelMargin")}
          <input
            type="number"
            min="0"
            step="any"
            required
            bind:value={travelMargin}
            aria-describedby="cover-margin-hint"
            {...status("travel_margin_seconds")}
          />
        </label>
        {@render problem("travel_margin_seconds")}
        <p id="cover-margin-hint">{t("form.travelMarginHint")}</p>
      </div>
      <div>
        <label>
          {t("form.directionPause")}
          <input
            type="number"
            min="1"
            step="1"
            required
            bind:value={directionPause}
            aria-describedby="cover-pause-hint"
            {...status("direction_pause_ms")}
          />
        </label>
        {@render problem("direction_pause_ms")}
        <p id="cover-pause-hint">{t("form.directionPauseHint")}</p>
      </div>
      <div>
        <div class="pair">
          <label>
            {t("form.inputOpen")}
            <select
              bind:value={inputOpen}
              required={hasButtons}
              {...status("input_open")}
            >
              {@render inputOptions()}
            </select>
          </label>
          <label>
            {t("form.inputClose")}
            <select
              bind:value={inputClose}
              required={hasButtons}
              {...status("input_close")}
            >
              {@render inputOptions()}
            </select>
          </label>
        </div>
        {@render problem("input_open")}
        {@render problem("input_close")}
      </div>
      <div>
        <label>
          {t("form.hold")}
          <input
            type="number"
            min="0"
            step="1"
            required={hasButtons}
            bind:value={hold}
            aria-describedby="cover-hold-hint"
            {...status("hold_ms")}
          />
        </label>
        {@render problem("hold_ms")}
        <p id="cover-hold-hint">{t("form.holdHint")}</p>
      </div>
    {:else}
      <div>
        <label>
          {t("form.output")}
          <select bind:value={output} {...status("output")} required>
            {@render outputOptions()}
          </select>
        </label>
        {@render problem("output")}
      </div>
    {/if}
    {#if deviceClass === "light"}
      <div>
        <label>
          {t("form.input")}
          <select bind:value={input} {...status("input")}>
            {@render inputOptions()}
          </select>
        </label>
        {@render problem("input")}
      </div>
    {/if}
    <div>
      <label>
        {t("form.id")}
        <input
          bind:value={() => id, (value) => (typedId = value)}
          required
          autocomplete="off"
          autocapitalize="none"
          spellcheck="false"
          aria-describedby="device-id-reminder"
          {...status("id")}
        />
      </label>
      {@render problem("id")}
      {#if edited}
        <IdChangeReminder
          id="device-id-reminder"
          from={edited.id}
          to={id}
          {entities}
          {hasPower}
        />
      {/if}
    </div>
    <div>
      <label class="check">
        <input
          type="checkbox"
          bind:checked={enabled}
          aria-describedby="device-enabled-hint"
        />
        {t("form.enabled")}
      </label>
      <p id="device-enabled-hint">{t(`${deviceClass}.enabledHint`)}</p>
    </div>

    <details>
      <summary>{t("form.more")}</summary>
      {#if deviceClass === "light"}
        <div>
          <label>
            {t("form.maxOutage")}
            <input
              type="number"
              min="0"
              step="1"
              bind:value={maxOutage}
              aria-describedby="light-max-outage-hint"
            />
          </label>
          <p id="light-max-outage-hint">{t("form.maxOutageHint")}</p>
        </div>
      {:else if deviceClass === "switch"}
        <div>
          <label>
            {t("form.requestValid")}
            <input
              type="number"
              min="1"
              max={MAX_SWITCH_MINUTES}
              step="1"
              bind:value={requestValid}
              aria-describedby="switch-request-valid-hint"
              {...status("request_valid_minutes")}
            />
          </label>
          {@render problem("request_valid_minutes")}
          <p id="switch-request-valid-hint">{t("form.requestValidHint")}</p>
        </div>
        <div>
          <!-- The limit and the pause work only together. -->
          <div class="pair">
            <label>
              {t("form.maxOn")}
              <input
                type="number"
                min="1"
                max={MAX_SWITCH_MINUTES}
                step="1"
                bind:value={maxOn}
                required={pause != null}
                aria-describedby="switch-limit-hint"
                {...status("max_on_minutes")}
              />
            </label>
            <label>
              {t("form.pause")}
              <input
                type="number"
                min="1"
                max={MAX_SWITCH_MINUTES}
                step="1"
                bind:value={pause}
                required={maxOn != null}
                aria-describedby="switch-limit-hint"
                {...status("pause_minutes")}
              />
            </label>
          </div>
          {@render problem("max_on_minutes")}
          {@render problem("pause_minutes")}
          <p id="switch-limit-hint">{t("form.limitHint")}</p>
        </div>
      {:else}
        <div>
          <div class="pair">
            <label>
              {t("form.tiltOpen")}
              <input
                type="number"
                min="0"
                step="any"
                required={tiltClose != null}
                bind:value={tiltOpen}
                aria-describedby="cover-tilt-hint"
                {...status("tilt_open_seconds")}
              />
            </label>
            <label>
              {t("form.tiltClose")}
              <input
                type="number"
                min="0"
                step="any"
                required={tiltOpen != null}
                bind:value={tiltClose}
                aria-describedby="cover-tilt-hint"
                {...status("tilt_close_seconds")}
              />
            </label>
          </div>
          {@render problem("tilt_open_seconds")}
          {@render problem("tilt_close_seconds")}
          <p id="cover-tilt-hint">{t("form.tiltHint")}</p>
        </div>
      {/if}
      {#if deviceClass !== "cover"}
        <div>
          <div class="pair">
            <label>
              {t("form.power")}
              <input
                type="number"
                min="0"
                step="any"
                bind:value={power}
                required={multiplier != null}
                aria-describedby="device-power-hint"
                {...status("power_watts")}
              />
            </label>
            <label>
              {t("form.multiplier")}
              <input
                type="number"
                min="0"
                step="any"
                bind:value={multiplier}
                aria-describedby="device-power-hint"
                {...status("power_multiplier")}
              />
            </label>
          </div>
          {@render problem("power_watts")}
          {@render problem("power_multiplier")}
          {#if power != null && multiplier != null}
            <output>
              {t("form.totalPower", {
                power,
                multiplier,
                total: power * multiplier,
              })}
            </output>
          {/if}
          <p id="device-power-hint">{t(`${deviceClass}.powerHint`)}</p>
        </div>
      {/if}
      <div>
        <label>
          {t("form.note")}
          <textarea bind:value={note} rows="3" {...status("note")}></textarea>
        </label>
        {@render problem("note")}
      </div>
    </details>

    <div class="actions">
      {#if failure}
        <p class="problem" role="alert">{failure}</p>
      {/if}
      <button type="submit" disabled={saving}>{t("form.save")}</button>
      <button type="button" disabled={saving} onclick={onclose}>
        {t("form.cancel")}
      </button>
      {#if edited}
        <button
          type="button"
          class="remove"
          disabled={saving}
          onclick={() => remove(edited)}
        >
          {t("form.delete")}
        </button>
      {/if}
    </div>
  </form>
</dialog>

<style>
  dialog {
    box-sizing: border-box;
    width: min(28rem, calc(100vw - 2rem));
    padding: 1rem 1rem 0;
    /* Keeps the edited field above the buttons. */
    scroll-padding-block: 1rem 5rem;
    /* Keeps the page below still at the end of the form. */
    overscroll-behavior: contain;
    border: 0;
    border-radius: 0.5rem;
  }

  dialog::backdrop {
    background: #0009;
  }

  form {
    display: grid;
    gap: 0.875rem;
  }

  details > div {
    margin-top: 0.875rem;
  }

  summary {
    padding-block: 0.5rem;
    cursor: pointer;
  }

  h2,
  p {
    margin: 0;
  }

  h2 {
    font-size: 1.125rem;
  }

  label {
    display: grid;
    gap: 0.25rem;
  }

  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.5rem;
    align-items: end;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  input,
  select,
  textarea,
  button {
    box-sizing: border-box;
    min-width: 0;
    padding: 0.5rem;
    /* Smaller text makes iOS zoom the page. */
    font: inherit;
  }

  .problem {
    font-weight: bold;
    color: light-dark(#b00020, #ff8a80);
  }

  textarea {
    resize: vertical;
  }

  /* The buttons stay in sight while the fields scroll. */
  .actions {
    position: sticky;
    bottom: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding-block: 0.75rem;
    border-top: 1px solid light-dark(#ccc, #555);
    background: Canvas;
  }

  .actions .problem {
    flex-basis: 100%;
  }

  .remove {
    margin-inline-start: auto;
    color: light-dark(#b00020, #ff8a80);
  }
</style>

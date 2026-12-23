<script lang="ts">
  import { tick } from "svelte";
  import {
    addLight,
    deleteLight,
    InvalidSetting,
    updateLight,
    type Light,
    type LightConfig,
  } from "./api";
  import { t } from "./i18n";
  import IdChangeReminder from "./IdChangeReminder.svelte";

  interface Props {
    /** The light to edit. Without it the form adds a new light. */
    light?: Light;
    lights: Light[];
    inputCount: number;
    outputCount: number;
    onclose: () => void;
  }

  const { light, lights, inputCount, outputCount, onclose }: Props = $props();

  // The fields start with the values from the moment of opening. Later changes
  // of the state must not overwrite what the user is typing.
  // svelte-ignore state_referenced_locally
  const edited = light;
  let name = $state(edited?.name ?? "");
  let area = $state(edited?.area ?? "");
  let enabled = $state(edited?.enabled ?? true);
  let output = $state(edited?.output);
  let input = $state(edited?.input ?? null);
  let maxOutage = $state(edited?.max_outage_minutes ?? null);
  let power = $state(edited?.power_watts ?? null);
  let multiplier = $state(edited?.power_multiplier ?? null);
  let note = $state(edited?.note ?? "");
  // Undefined until the user changes the suggested identifier
  let typedId = $state(edited?.id);

  let saving = $state(false);
  let invalid = $state<InvalidSetting>();
  let failure = $state<string>();
  let form: HTMLFormElement;

  const id = $derived(typedId ?? suggestId(area, name));
  const areas = $derived(
    [...new Set(lights.map((other) => other.area))].filter(
      (other) => other !== null,
    ),
  );

  /** Describes a problem reported by the server. */
  function describe({ field, code, message }: InvalidSetting): string {
    // The server may report a problem that has no text here. Its own message
    // is then better than nothing.
    const key = `problem.${field}.${code}` as "problem.id.invalid";
    return t(key, { defaultValue: message });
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
      ? { "aria-invalid": true, "aria-describedby": "light-problem" }
      : {};
  }

  /** Default IDs of the entities that the light has in Home Assistant */
  function entities(id: string): string[] {
    const light = `light.${id}`;
    return edited?.power_watts == null
      ? [light]
      : [light, `sensor.light_${id}_power`];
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

  function owners(channel: "input" | "output", number: number): string {
    return lights
      .filter((other) => other[channel] === number && other.id !== edited?.id)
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
    if (output === undefined) return;
    const config: LightConfig = {
      id,
      name: name.trim(),
      area: area.trim() || null,
      enabled,
      output,
      input,
      // Empty fields may also be undefined.
      max_outage_minutes: maxOutage ?? null,
      power_watts: power ?? null,
      power_multiplier: multiplier ?? null,
      note: note.trim() || null,
    };
    if (!edited) {
      run(() => addLight(config));
    } else if (
      edited.id === id ||
      confirm(t("idChange.confirm", { from: edited.id, to: id }))
    ) {
      run(() => updateLight(edited.id, config));
    }
  }

  function remove({ id, name }: Light) {
    if (confirm(t("form.confirmDelete", { name }))) {
      run(() => deleteLight(id));
    }
  }

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

{#snippet problem(field: string)}
  {#if invalid?.field === field}
    <p class="problem" id="light-problem" role="alert">
      {describe(invalid)}
    </p>
  {/if}
{/snippet}

<!-- The form stays open while saving to show the result. -->
<dialog
  {@attach open}
  closedby={saving ? "none" : "closerequest"}
  oncancel={(event) => {
    if (saving) event.preventDefault();
  }}
  {onclose}
  aria-labelledby="light-form-title"
>
  <form bind:this={form} onsubmit={save} oninvalidcapture={reveal}>
    <h2 id="light-form-title">
      {edited ? t("form.editLight") : t("form.newLight")}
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
    <div>
      <label>
        {t("form.output")}
        <select bind:value={output} {...status("output")} required>
          <option value={undefined} disabled>{t("form.choose")}</option>
          {#each { length: outputCount }, number}
            {const owner = $derived(owners("output", number))}
            <option value={number} disabled={owner !== ""}>
              {owner ? t("form.outputTaken", { number, owner }) : number}
            </option>
          {/each}
        </select>
      </label>
      {@render problem("output")}
    </div>
    <div>
      <label>
        {t("form.input")}
        <select bind:value={input} {...status("input")}>
          <option value={null}>{t("form.none")}</option>
          {#each { length: inputCount }, number}
            {const owner = $derived(owners("input", number))}
            <option value={number}>{number}{owner && ` – ${owner}`}</option>
          {/each}
        </select>
      </label>
      {@render problem("input")}
    </div>
    <div>
      <label>
        {t("form.id")}
        <input
          bind:value={() => id, (value) => (typedId = value)}
          required
          autocomplete="off"
          autocapitalize="none"
          spellcheck="false"
          aria-describedby="light-id-reminder"
          {...status("id")}
        />
      </label>
      {@render problem("id")}
      {#if edited}
        <IdChangeReminder
          id="light-id-reminder"
          from={edited.id}
          to={id}
          {entities}
        />
      {/if}
    </div>
    <div>
      <label class="check">
        <input
          type="checkbox"
          bind:checked={enabled}
          aria-describedby="light-enabled-hint"
        />
        {t("form.enabled")}
      </label>
      <p id="light-enabled-hint">{t("form.enabledHint")}</p>
    </div>

    <details>
      <summary>{t("form.more")}</summary>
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
      <div>
        <div class="power">
          <label>
            {t("form.power")}
            <input
              type="number"
              min="0"
              step="any"
              bind:value={power}
              required={multiplier != null}
              aria-describedby="light-power-hint"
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
              aria-describedby="light-power-hint"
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
        <p id="light-power-hint">{t("form.powerHint")}</p>
      </div>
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

  .power {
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

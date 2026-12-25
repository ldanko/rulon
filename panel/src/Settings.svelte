<script lang="ts">
  import { DEVICE_FILE_URL, replaceDeviceFile } from "./api";
  import { t } from "./i18n";

  interface Props {
    connected: boolean;
    onclose: () => void;
  }

  const { connected, onclose }: Props = $props();

  let input: HTMLInputElement;
  let sending = $state(false);
  let result = $state.raw<{ failed: boolean; text: string }>();

  async function upload() {
    const file = input.files?.[0];
    if (!file) return;
    result = undefined;
    if (confirm(t("deviceFile.confirm", { name: file.name }))) {
      sending = true;
      try {
        await replaceDeviceFile(file);
        result = { failed: false, text: t("deviceFile.replaced") };
      } catch (error) {
        console.error(error);
        const reason = error instanceof Error ? error.message : String(error);
        result = {
          failed: true,
          text: `${t("deviceFile.failed")}\n${reason}`,
        };
      } finally {
        sending = false;
      }
    }
    // Allows choosing the same file again after it is corrected.
    input.value = "";
  }
</script>

<!-- Operations on the whole application, needed only from time to time. -->
<dialog
  {@attach (dialog) => dialog.showModal()}
  closedby={sending ? "none" : "closerequest"}
  oncancel={(event) => {
    if (sending) event.preventDefault();
  }}
  {onclose}
  aria-labelledby="settings-title"
>
  <h2 id="settings-title">{t("settings.title")}</h2>
  <h3>{t("deviceFile.title")}</h3>
  <p>{t("deviceFile.hint")}</p>
  <div class="actions">
    <a href={DEVICE_FILE_URL} download="devices.toml">
      {t("deviceFile.download")}
    </a>
    <button disabled={!connected || sending} onclick={() => input.click()}>
      {t("deviceFile.upload")}
    </button>
    <input bind:this={input} type="file" hidden onchange={upload} />
  </div>
  {#if result}
    <p
      class={["result", { failed: result.failed }]}
      role={result.failed ? "alert" : "status"}
    >
      {result.text}
    </p>
  {/if}
  <div class="actions close">
    <button disabled={sending} onclick={onclose}>{t("settings.close")}</button>
  </div>
</dialog>

<style>
  dialog {
    box-sizing: border-box;
    width: min(28rem, calc(100vw - 2rem));
    padding: 1rem 1rem 0;
    /* Keeps the page below still at the end of the dialog. */
    overscroll-behavior: contain;
    border: 0;
    border-radius: 0.5rem;
  }

  dialog::backdrop {
    background: #0009;
  }

  h2,
  h3,
  p {
    margin: 0;
  }

  h2 {
    font-size: 1.125rem;
  }

  h3 {
    margin-block: 0.875rem 0.25rem;
    font-size: 1rem;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding-block: 0.75rem;
  }

  .close {
    border-top: 1px solid light-dark(#ccc, #555);
  }

  a,
  button {
    box-sizing: border-box;
    padding: 0.5rem;
    font: inherit;
  }

  /* The link looks like the button next to it. */
  a {
    display: flex;
    align-items: center;
    border: 1px solid light-dark(#767676, #858585);
    border-radius: 0.1875rem;
    background: light-dark(#efefef, #6b6b6b);
    color: ButtonText;
    text-decoration: none;
  }

  .result {
    padding-bottom: 0.75rem;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .failed {
    color: light-dark(#b00020, #ff8a80);
  }
</style>

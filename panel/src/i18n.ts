import i18next, { type ResourceLanguage } from "i18next";
import type en from "./locales/en.json";

declare module "i18next" {
  interface CustomTypeOptions {
    // The compiler checks the keys used in the code against the English texts.
    resources: { translation: typeof en };
  }
}

// Every file in `locales` is a language, named with its code, like `pl.json`.
const languages = Object.fromEntries(
  Object.entries(
    import.meta.glob<ResourceLanguage>("./locales/*.json", {
      eager: true,
      import: "default",
    }),
  ).map(([path, translation]) => [
    path.replace(/^.*\/|\.json$/g, ""),
    { translation },
  ]),
);

// The first language of the browser that the panel has. `pl-PL` matches `pl`.
const language =
  navigator.languages
    .flatMap((code) => [code, code.split("-")[0]])
    .find((code) => code in languages) ?? "en";

i18next.init({
  lng: language,
  fallbackLng: "en",
  resources: languages,
  // Translation tools may leave an empty text for a missing translation.
  returnEmptyString: false,
  // Svelte escapes the texts.
  interpolation: { escapeValue: false },
});

export const t = i18next.t;

document.documentElement.lang = language;
document.title = t("title");

import list from "./locales.json";

/**
 * The languages Yardmaster ships a folder for in `src/locales/`, listed in
 * `locales.json` (read by `scripts/i18n.mjs` too). English is the source language and
 * the fallback for every missing or empty string; a language marked `required` must be
 * complete or CI fails. To add a language: add a line to `locales.json`, run
 * `pnpm i18n:sync` (it creates the folder with every key empty), and translate. A
 * language shows in Settings → Appearance → Language once at least `PICKER_COVERAGE` of
 * its strings are translated.
 */
export interface LocaleInfo {
  /** BCP 47 tag, also the folder name under `src/locales/`. */
  code: string;
  /** The language's name in English, for issues and the README. */
  english: string;
  /** The language's name in itself, as the picker shows it. */
  native: string;
  /** CI fails while any string of this language is empty. */
  required?: boolean;
}

export const SOURCE_LOCALE = "en";

export const LOCALES: readonly LocaleInfo[] = list;

/** Share of translated strings a language needs before the picker offers it. */
export const PICKER_COVERAGE = 0.6;

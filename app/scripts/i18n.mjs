#!/usr/bin/env node
// Keeps every language in src/locales/ in step with English (the source language).
//
//   node scripts/i18n.mjs check   CI: fail on missing or stale keys, a placeholder or tag
//                                 the English string does not have, a missing plural
//                                 form, or an empty string in a `required` language.
//   node scripts/i18n.mjs sync    Write every language's files in English key order:
//                                 add missing keys as "" (empty = falls back to English),
//                                 drop keys English no longer has, keep translations.
//   node scripts/i18n.mjs stats   Print how much of each language is translated.
//
// Plural keys follow i18next JSON v4: `key_one`, `key_other`, … English defines the
// forms English needs; every other language needs the forms its own
// `Intl.PluralRules` lists (Turkish: one, other; Russian: one, few, many, other).
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "src");
const localesDir = join(root, "locales");
const LOCALES = JSON.parse(readFileSync(join(root, "i18n", "locales.json"), "utf8"));
const SOURCE = "en";
const SUFFIXES = ["zero", "one", "two", "few", "many", "other"];
const PLACEHOLDER = /\{\{\s*(\w+)\s*\}\}/g;
const TAG = /<(\w+)>/g;

const mode = process.argv[2] ?? "check";
// `--langs en,tr` limits the run to those languages (while strings are being extracted).
const langsArg = process.argv.indexOf("--langs");
const only = langsArg > 0 ? new Set((process.argv[langsArg + 1] ?? "").split(",")) : null;
if (!["check", "sync", "stats"].includes(mode)) {
  console.error(`usage: node scripts/i18n.mjs check|sync|stats (got ${mode})`);
  process.exit(2);
}

function readJson(path) {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (e) {
    throw new Error(`${path}: ${e.message}`);
  }
}

function splitPlural(key) {
  const i = key.lastIndexOf("_");
  if (i > 0 && SUFFIXES.includes(key.slice(i + 1))) return [key.slice(0, i), key.slice(i + 1)];
  return [key, null];
}

const set = (re, s) => new Set([...s.matchAll(re)].map((m) => m[1]));

/** The keys `lang` needs for one English table, in English order, each with its English source. */
function expectedKeys(source, lang) {
  const forms = new Intl.PluralRules(lang).resolvedOptions().pluralCategories;
  const out = new Map();
  for (const [key, value] of Object.entries(source)) {
    const [base, suffix] = splitPlural(key);
    if (suffix === null || lang === SOURCE) {
      out.set(key, value);
      continue;
    }
    // A plural group: the language's own forms, each checked against English `other`.
    const other = source[`${base}_other`] ?? value;
    for (const f of SUFFIXES.filter((s) => forms.includes(s))) {
      if (!out.has(`${base}_${f}`)) out.set(`${base}_${f}`, source[`${base}_${f}`] ?? other);
    }
  }
  return out;
}

const namespaces = readdirSync(join(localesDir, SOURCE))
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.slice(0, -5))
  .sort();

const problems = [];
const stats = [];

for (const locale of LOCALES.filter((l) => !only || only.has(l.code))) {
  const lang = locale.code;
  const dir = join(localesDir, lang);
  let total = 0;
  let done = 0;
  for (const ns of namespaces) {
    const source = readJson(join(localesDir, SOURCE, `${ns}.json`));
    const path = join(dir, `${ns}.json`);
    const where = `${lang}/${ns}.json`;
    const table = existsSync(path) ? readJson(path) : null;
    if (table === null && mode === "check") {
      problems.push(`${where}: missing file (run pnpm i18n:sync)`);
    }
    const have = table ?? {};
    const expected = expectedKeys(source, lang);

    for (const [key, english] of expected) {
      total += 1;
      const value = have[key];
      if (value === undefined) {
        if (mode === "check") problems.push(`${where}: missing key "${key}"`);
        continue;
      }
      if (typeof value !== "string") {
        problems.push(`${where}: "${key}" is not a string`);
        continue;
      }
      if (lang === SOURCE && value === "") problems.push(`${where}: "${key}" is empty in English`);
      if (value === "") {
        if (locale.required) problems.push(`${where}: "${key}" is not translated`);
        continue;
      }
      done += 1;
      if (lang === SOURCE) continue;
      const known = set(PLACEHOLDER, english);
      for (const p of set(PLACEHOLDER, value)) {
        if (!known.has(p)) problems.push(`${where}: "${key}" uses {{${p}}}, English has no such placeholder`);
      }
      const tags = set(TAG, english);
      const got = set(TAG, value);
      for (const tag of tags) if (!got.has(tag)) problems.push(`${where}: "${key}" lost the <${tag}> tag`);
      for (const tag of got) if (!tags.has(tag)) problems.push(`${where}: "${key}" adds a <${tag}> tag English does not have`);
    }
    for (const key of Object.keys(have)) {
      if (!expected.has(key) && mode === "check") problems.push(`${where}: stale key "${key}" (run pnpm i18n:sync)`);
    }

    if (mode === "sync") {
      const next = {};
      for (const key of expected.keys()) {
        const v = have[key];
        next[key] = lang === SOURCE ? v : typeof v === "string" ? v : "";
      }
      const dropped = Object.keys(have).filter((k) => !expected.has(k));
      if (dropped.length) console.log(`${where}: dropped ${dropped.length} stale key(s): ${dropped.join(", ")}`);
      mkdirSync(dir, { recursive: true });
      const text = `${JSON.stringify(next, null, 2)}\n`;
      if (!existsSync(path) || readFileSync(path, "utf8") !== text) writeFileSync(path, text);
    }
  }
  stats.push({ lang, name: locale.english, done, total });
}

for (const entry of readdirSync(localesDir, { withFileTypes: true })) {
  if (!only && entry.isDirectory() && !LOCALES.some((l) => l.code === entry.name)) {
    problems.push(`${entry.name}/: folder for a language that src/i18n/locales.json does not list`);
  }
}

if (mode === "stats" || mode === "sync") {
  for (const s of stats) {
    const pct = s.total ? Math.floor((100 * s.done) / s.total) : 0;
    console.log(`${s.lang.padEnd(6)} ${s.name.padEnd(22)} ${String(pct).padStart(3)}%  ${s.done}/${s.total}`);
  }
}

if (problems.length) {
  for (const p of problems) console.error(p);
  console.error(`\n${problems.length} i18n problem(s).`);
  process.exit(1);
}
if (mode === "check") console.log(`i18n: ${only ? only.size : LOCALES.length} languages, ${namespaces.length} namespaces, all in step with English.`);

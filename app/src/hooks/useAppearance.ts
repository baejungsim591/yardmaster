import { useLayoutEffect } from "react";
import { resolveLanguage, setLanguage } from "../i18n";
import type { AppSettings } from "../types";

/**
 * Push the appearance settings onto `<html>` as data attributes and one inline
 * variable; `styles.css` does the rest. "system" is resolved here with `matchMedia`
 * so the stylesheet needs a single dark block instead of a media query and a class.
 */
export function useAppearance(s: AppSettings) {
  useLayoutEffect(() => {
    const root = document.documentElement;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const applyTheme = () => {
      root.dataset.theme = s.theme === "system" ? (media.matches ? "dark" : "light") : s.theme;
    };
    applyTheme();
    media.addEventListener("change", applyTheme);
    root.dataset.accent = s.accent;
    root.dataset.text = s.text_size;
    root.dataset.weight = s.text_weight;
    if (s.colored_agent_icons) delete root.dataset.agentIcons;
    else root.dataset.agentIcons = "mono";
    root.style.setProperty("--panel-alpha", String(s.panel_opacity / 100));
    return () => media.removeEventListener("change", applyTheme);
  }, [s.theme, s.accent, s.text_size, s.text_weight, s.panel_opacity, s.colored_agent_icons]);
}

/**
 * Apply the interface language: the setting, or the OS language under "system" (followed
 * live when the OS language changes). Sets `<html lang>` for hyphenation and screen readers.
 */
export function useLanguage(setting: string) {
  useLayoutEffect(() => {
    const apply = () => {
      const lang = resolveLanguage(setting);
      setLanguage(lang);
      document.documentElement.lang = lang;
    };
    apply();
    window.addEventListener("languagechange", apply);
    return () => window.removeEventListener("languagechange", apply);
  }, [setting]);
}

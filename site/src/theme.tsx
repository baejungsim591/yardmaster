import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

export type Theme = "light" | "dark";
type Pref = Theme | "system";

interface ThemeState {
  pref: Pref;
  resolved: Theme;
  toggle: () => void;
}

const Ctx = createContext<ThemeState | null>(null);
const KEY = "theme";
const media = () => window.matchMedia("(prefers-color-scheme: dark)");

function readPref(): Pref {
  try {
    const v = localStorage.getItem(KEY);
    return v === "light" || v === "dark" ? v : "system";
  } catch {
    return "system";
  }
}

/** Owns the scheme: `data-theme` on <html> (read by `color-scheme`) and the resolved
 * value the captures use to pick their dark or light file. */
export function ThemeProvider({ children }: { children: ReactNode }) {
  // The page is rendered once on the server (Astro), so the first render cannot read
  // the browser: start from the defaults, then adopt the stored and system values.
  const [pref, setPref] = useState<Pref>("system");
  const [system, setSystem] = useState<Theme>("light");
  const [ready, setReady] = useState(false);

  useEffect(() => {
    const m = media();
    setPref(readPref());
    setSystem(m.matches ? "dark" : "light");
    setReady(true);
    const onChange = () => setSystem(m.matches ? "dark" : "light");
    m.addEventListener("change", onChange);
    return () => m.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    if (!ready) return;
    const root = document.documentElement;
    if (pref === "system") {
      delete root.dataset.theme;
      localStorage.removeItem(KEY);
    } else {
      root.dataset.theme = pref;
      localStorage.setItem(KEY, pref);
    }
  }, [pref, ready]);

  const resolved: Theme = pref === "system" ? system : pref;
  const toggle = useCallback(() => setPref(resolved === "dark" ? "light" : "dark"), [resolved]);
  const value = useMemo(() => ({ pref, resolved, toggle }), [pref, resolved, toggle]);
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useTheme(): ThemeState {
  const v = useContext(Ctx);
  if (!v) throw new Error("useTheme outside ThemeProvider");
  return v;
}

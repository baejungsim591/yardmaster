import { StrictMode } from "react";
import { App } from "./App";
import type { Contributor } from "./content";
import { ThemeProvider } from "./theme";

/** The landing page as one React island (mounted by src/pages/index.astro). */
export function Landing({ contributors = null }: { contributors?: Contributor[] | null }) {
  return (
    <StrictMode>
      <ThemeProvider>
        <App contributors={contributors} />
      </ThemeProvider>
    </StrictMode>
  );
}

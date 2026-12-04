import { StrictMode } from "react";
import { App } from "./App";
import { ThemeProvider } from "./theme";

/** The landing page as one React island (mounted by src/pages/index.astro). */
export function Landing() {
  return (
    <StrictMode>
      <ThemeProvider>
        <App />
      </ThemeProvider>
    </StrictMode>
  );
}

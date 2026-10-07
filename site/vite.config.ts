import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Static landing page for yardmaster.dev, deployed to Cloudflare Pages from `dist/`.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: { port: 5180, strictPort: true },
  build: { target: ["es2022", "safari15"] },
});

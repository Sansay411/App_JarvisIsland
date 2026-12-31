import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The QA pages (`qa/*.html`) are served by the dev server and never shipped.
// Tauri expects a fixed dev port and `dist/index.html` as the primary entry.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: "es2022",
    minify: true,
    sourcemap: false,
  },
});

import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Tauri opens http://localhost:5173 in development (src-tauri/tauri.conf.json) and loads dist/ in a build.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { outDir: "dist", emptyOutDir: true, target: "chrome120", sourcemap: false },
});

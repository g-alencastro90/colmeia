import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri espera um servidor dev em porta fixa.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1430,
    strictPort: true,
  },
  build: {
    target: "es2021",
  },
});

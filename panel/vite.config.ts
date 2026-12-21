import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  server: {
    // Run `cargo run -p rulon` as the backend.
    proxy: { "/api": "http://127.0.0.1:8080" },
  },
});

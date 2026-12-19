import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      // author's call: dev server forwards API calls to the local Express backend.
      "/api": "http://127.0.0.1:8787",
    },
  },
  test: {
    include: ["src/**/*.test.ts"],
  },
});

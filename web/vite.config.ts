import { readFileSync } from "node:fs";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { mockMiddleware } from "./mock/server.ts";

const pkg = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")) as { version: string };

// `npm run dev` talks to the mock; `TWB_API=http://127.0.0.1:port npm run dev` talks to a running program.
export default defineConfig(({ mode }) => {
  const api = process.env.TWB_API;
  return {
    define: { __APP_VERSION__: JSON.stringify(pkg.version) },
    plugins: [react(), ...(api || mode === "test" ? [] : [mockMiddleware()])],
    server: { host: "127.0.0.1", ...(api ? { proxy: { "/api": api } } : {}) },
    build: { target: "es2023", sourcemap: false, assetsInlineLimit: 0 },
    test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}", "mock/**/*.test.ts"], setupFiles: ["src/kit/testSetup.ts"] },
  };
});

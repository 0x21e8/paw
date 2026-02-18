import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { icpBindgen } from "@icp-sdk/bindgen/plugins/vite";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

function resolveBackendCanisterId(): string {
  const explicit =
    process.env.CANISTER_ID_BACKEND?.trim() ??
    process.env.VITE_BACKEND_CANISTER_ID?.trim();
  if (explicit) {
    return explicit;
  }

  const rootDir = path.dirname(fileURLToPath(import.meta.url));
  const localIdsPath = path.resolve(
    rootDir,
    "../.icp/cache/mappings/local.ids.json",
  );

  if (existsSync(localIdsPath)) {
    try {
      const raw = readFileSync(localIdsPath, "utf-8");
      const parsed = JSON.parse(raw) as { backend?: string };
      const discovered = parsed.backend?.trim();
      if (discovered) {
        return discovered;
      }
    } catch (error) {
      throw new Error(
        `Failed to parse ${localIdsPath}: ${
          error instanceof Error ? error.message : String(error)
        }`,
      );
    }
  }

  throw new Error(
    "Missing backend canister ID. Set CANISTER_ID_BACKEND or run local deploy so .icp/cache/mappings/local.ids.json exists.",
  );
}

const backendCanisterId = resolveBackendCanisterId();
const localGatewayHost =
  process.env.VITE_LOCAL_IC_GATEWAY_HOST?.trim() ?? "127.0.0.1";
const localGatewayPort =
  process.env.VITE_LOCAL_IC_GATEWAY_PORT?.trim() ?? "8000";

// https://vite.dev/config/
export default defineConfig({
  plugins: [
    react(),
    icpBindgen({
      didFile: "../agent-wallet.did",
      outDir: "./src/backend/api",
    }),
  ],
  define: {
    global: "globalThis",
  },
  server: {
    headers: {
      // Pass canister environment via cookie for local dev
      "Set-Cookie": `ic_env=${encodeURIComponent(
        JSON.stringify({
          backendCanisterId,
        }),
      )}; Path=/`,
    },
    proxy: {
      "/api": {
        target: `http://${localGatewayHost}:${localGatewayPort}`,
        changeOrigin: true,
      },
    },
  },
});

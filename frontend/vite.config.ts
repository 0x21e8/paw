import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { icpBindgen } from "@icp-sdk/bindgen/plugins/vite";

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
          backendCanisterId:
            process.env.CANISTER_ID_BACKEND ?? "bkyz2-fmaaa-aaaaa-qaaaq-cai",
        })
      )}; Path=/`,
    },
    proxy: {
      "/api": {
        target: "http://127.0.0.1:8000",
        changeOrigin: true,
      },
    },
  },
});

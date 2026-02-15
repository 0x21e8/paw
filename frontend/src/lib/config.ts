/**
 * Runtime configuration for canister IDs and network settings.
 *
 * In production the asset canister injects an `ic_env` cookie.
 * During local dev the Vite dev-server sets that cookie via response headers.
 * Falls back to sensible defaults.
 */

interface IcEnv {
  backendCanisterId?: string;
  rootKey?: string;
}

function readIcEnv(): IcEnv {
  try {
    const match = document.cookie
      .split("; ")
      .find((row) => row.startsWith("ic_env="));
    if (match) {
      return JSON.parse(decodeURIComponent(match.split("=")[1]));
    }
  } catch {
    // fall through
  }
  return {};
}

const env = readIcEnv();

export const IS_LOCAL =
  window.location.hostname === "localhost" ||
  window.location.hostname === "127.0.0.1";

export const BACKEND_CANISTER_ID =
  env.backendCanisterId ?? "bkyz2-fmaaa-aaaaa-qaaaq-cai";

export const IC_HOST = IS_LOCAL
  ? "http://127.0.0.1:8000"
  : "https://icp-api.io";

export const II_URL = IS_LOCAL
  ? `http://rdmx6-jaaaa-aaaaa-aaadq-cai.localhost:8000`
  : "https://identity.ic0.app";

export const IC_ROOT_KEY = env.rootKey ?? undefined;

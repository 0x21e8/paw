/**
 * Runtime configuration for canister IDs and network settings.
 *
 * In production the asset canister injects an `ic_env` cookie.
 * During local dev the Vite dev-server sets that cookie via response headers.
 */

interface IcEnv {
  backendCanisterId?: string;
  backend?: string;
  canisterIdBackend?: string;
  rootKey?: string;
}

function parseIcEnvValue(rawValue: string): IcEnv {
  try {
    const parsed = JSON.parse(rawValue);
    if (parsed && typeof parsed === "object") {
      return parsed as IcEnv;
    }
  } catch {
    // Continue with query-string format parsing.
  }

  const params = new URLSearchParams(rawValue);
  const backendFromPublicCanister = params.get("PUBLIC_CANISTER_ID:backend") ?? undefined;
  const rootKey = params.get("ic_root_key") ?? undefined;

  if (!backendFromPublicCanister && !rootKey) {
    return {};
  }

  return {
    backendCanisterId: backendFromPublicCanister,
    rootKey,
  };
}

function readIcEnv(): IcEnv {
  try {
    const match = document.cookie
      .split("; ")
      .find((row) => row.startsWith("ic_env="));
    if (match) {
      const value = match.slice("ic_env=".length);
      return parseIcEnvValue(decodeURIComponent(value));
    }
  } catch {
    // fall through
  }
  return {};
}

const env = readIcEnv();
const backendCanisterId =
  env.backendCanisterId?.trim() ||
  env.backend?.trim() ||
  env.canisterIdBackend?.trim() ||
  (import.meta.env.VITE_BACKEND_CANISTER_ID as string | undefined)?.trim();

const localGatewayHost =
  (import.meta.env.VITE_LOCAL_IC_GATEWAY_HOST as string | undefined)?.trim() ||
  "127.0.0.1";
const localGatewayPort =
  (import.meta.env.VITE_LOCAL_IC_GATEWAY_PORT as string | undefined)?.trim() ||
  "8000";

if (!backendCanisterId) {
  throw new Error(
    "Missing backend canister ID. " +
      "Set VITE_BACKEND_CANISTER_ID (or CANISTER_ID_BACKEND for local Vite) " +
      "or provide ic_env with backendCanisterId/backend/canisterIdBackend.",
  );
}

export const IS_LOCAL =
  window.location.hostname === "localhost" ||
  window.location.hostname === "127.0.0.1";

export const BACKEND_CANISTER_ID = backendCanisterId;

export const IC_HOST = IS_LOCAL
  ? `http://${localGatewayHost}:${localGatewayPort}`
  : "https://icp-api.io";

export const II_URL = IS_LOCAL
  ? `http://rdmx6-jaaaa-aaaaa-aaadq-cai.localhost:${localGatewayPort}`
  : "https://identity.ic0.app";

export const IC_ROOT_KEY = env.rootKey ?? undefined;

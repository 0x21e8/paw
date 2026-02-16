import { parseInviteUrl } from "./invite-url.js";

export interface StoredBootstrapConfig {
  version: 1;
  canisterId: string;
  host: string;
  updatedAtNs: bigint;
}

interface StoredBootstrapConfigFile {
  version: number;
  canisterId: string;
  host: string;
  updatedAtNs: string;
}

export interface ResolveBootstrapConfigInput {
  canisterId?: string;
  host?: string;
  inviteUrl?: string;
  inviteId?: string;
  inviteSecret?: string;
  identityPath: string;
  configPath?: string;
}

export interface ResolvedBootstrapConfig {
  canisterId: string;
  host: string;
  inviteId?: string;
  inviteSecret?: string;
  bootstrapConfigPath: string;
}

function normalizeText(value: string | undefined): string | undefined {
  const trimmed = value?.trim();
  return trimmed ? trimmed : undefined;
}

function ensureEqual(
  name: string,
  left: string | undefined,
  right: string | undefined,
): void {
  if (!left || !right || left === right) {
    return;
  }

  throw new Error(
    `Bootstrap ${name} mismatch: received conflicting values "${left}" and "${right}"`,
  );
}

function ensurePairedInviteCredentials(
  inviteId: string | undefined,
  inviteSecret: string | undefined,
): void {
  if ((inviteId && !inviteSecret) || (!inviteId && inviteSecret)) {
    throw new Error(
      "Invalid invite credentials: inviteId and inviteSecret must be provided together",
    );
  }
}

function toStoredFile(
  config: StoredBootstrapConfig,
): StoredBootstrapConfigFile {
  return {
    version: config.version,
    canisterId: config.canisterId,
    host: config.host,
    updatedAtNs: config.updatedAtNs.toString(),
  };
}

function fromStoredFile(
  value: StoredBootstrapConfigFile,
): StoredBootstrapConfig {
  if (value.version !== 1) {
    throw new Error(`Unsupported bootstrap config version: ${value.version}`);
  }
  if (!value.canisterId || !value.host || !value.updatedAtNs) {
    throw new Error("Invalid bootstrap config file: missing required fields");
  }

  return {
    version: 1,
    canisterId: value.canisterId,
    host: value.host,
    updatedAtNs: BigInt(value.updatedAtNs),
  };
}

async function fileExists(path: string): Promise<boolean> {
  try {
    // @ts-ignore - node built-in module types are not bundled in this repo root.
    const fs = await import("node:fs/promises");
    await fs.access(path);
    return true;
  } catch {
    return false;
  }
}

export function defaultBootstrapConfigPath(identityPath: string): string {
  return `${identityPath}.agent-wallet.json`;
}

export async function readBootstrapConfig(
  configPath: string,
): Promise<StoredBootstrapConfig | undefined> {
  if (!(await fileExists(configPath))) {
    return undefined;
  }

  // @ts-ignore - node built-in module types are not bundled in this repo root.
  const fs = await import("node:fs/promises");
  const raw = await fs.readFile(configPath, "utf8");
  const decoded = JSON.parse(raw) as StoredBootstrapConfigFile;
  return fromStoredFile(decoded);
}

export async function writeBootstrapConfig(
  configPath: string,
  config: StoredBootstrapConfig,
): Promise<void> {
  // @ts-ignore - node built-in module types are not bundled in this repo root.
  const fs = await import("node:fs/promises");
  // @ts-ignore - node built-in module types are not bundled in this repo root.
  const path = await import("node:path");

  await fs.mkdir(path.dirname(configPath), { recursive: true });
  await fs.writeFile(
    configPath,
    JSON.stringify(toStoredFile(config), null, 2),
    { mode: 0o600 },
  );
}

export function resolveBootstrapConfig(
  input: ResolveBootstrapConfigInput,
  persisted?: StoredBootstrapConfig,
): ResolvedBootstrapConfig {
  const parsedInvite = input.inviteUrl ? parseInviteUrl(input.inviteUrl) : undefined;

  const envCanisterId = normalizeText(input.canisterId);
  const inviteCanisterId = normalizeText(parsedInvite?.canisterId);
  const persistedCanisterId = normalizeText(persisted?.canisterId);
  ensureEqual("canister id", envCanisterId, inviteCanisterId);
  ensureEqual("canister id", envCanisterId, persistedCanisterId);
  ensureEqual("canister id", inviteCanisterId, persistedCanisterId);

  const canisterId = envCanisterId ?? inviteCanisterId ?? persistedCanisterId;
  if (!canisterId) {
    throw new Error(
      "Missing canister id. Provide canisterId, include canister_id in invite URL, or bootstrap from a previously persisted config.",
    );
  }

  const envInviteId = normalizeText(input.inviteId);
  const envInviteSecret = normalizeText(input.inviteSecret);
  const inviteUrlInviteId = normalizeText(parsedInvite?.inviteId);
  const inviteUrlInviteSecret = normalizeText(parsedInvite?.inviteSecret);
  ensureEqual("invite id", envInviteId, inviteUrlInviteId);
  ensureEqual("invite secret", envInviteSecret, inviteUrlInviteSecret);

  const inviteId = envInviteId ?? inviteUrlInviteId;
  const inviteSecret = envInviteSecret ?? inviteUrlInviteSecret;
  ensurePairedInviteCredentials(inviteId, inviteSecret);

  const host =
    normalizeText(input.host) ??
    normalizeText(persisted?.host) ??
    "https://icp-api.io";
  const bootstrapConfigPath =
    input.configPath ?? defaultBootstrapConfigPath(input.identityPath);

  return {
    canisterId,
    host,
    inviteId,
    inviteSecret,
    bootstrapConfigPath,
  };
}

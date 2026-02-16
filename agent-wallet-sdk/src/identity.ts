import type { IdentityLike } from "./types.js";

export interface IdentityAdapter<TIdentity extends IdentityLike = IdentityLike> {
  generate(): TIdentity;
  fromPem(pem: string): TIdentity;
}

export interface LoadOrCreateIdentityInput<TIdentity extends IdentityLike = IdentityLike> {
  identityPath: string;
  identity?: TIdentity;
  adapter?: IdentityAdapter<TIdentity>;
}

export interface LoadOrCreateIdentityResult<TIdentity extends IdentityLike = IdentityLike> {
  identity: TIdentity;
  created: boolean;
}

async function loadDefaultAdapter(): Promise<IdentityAdapter<IdentityLike>> {
  // @ts-ignore - optional peer dependency resolved in consumer projects.
  const mod = await import("@icp-sdk/core/identity");
  return {
    generate: () => mod.Ed25519KeyIdentity.generate(),
    fromPem: (pem: string) => mod.Ed25519KeyIdentity.fromPem(pem),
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

export async function loadOrCreateIdentity<TIdentity extends IdentityLike>(
  input: LoadOrCreateIdentityInput<TIdentity>,
): Promise<LoadOrCreateIdentityResult<TIdentity>> {
  if (input.identity) {
    return {
      identity: input.identity,
      created: false,
    };
  }

  const adapter =
    input.adapter ?? ((await loadDefaultAdapter()) as unknown as IdentityAdapter<TIdentity>);

  // @ts-ignore - node built-in module types are not bundled in this repo root.
  const fs = await import("node:fs/promises");
  // @ts-ignore - node built-in module types are not bundled in this repo root.
  const path = await import("node:path");

  if (await fileExists(input.identityPath)) {
    const pem = await fs.readFile(input.identityPath, "utf8");
    return {
      identity: adapter.fromPem(pem),
      created: false,
    };
  }

  const identity = adapter.generate();
  await fs.mkdir(path.dirname(input.identityPath), { recursive: true });
  await fs.writeFile(input.identityPath, identity.toPem(), {
    mode: 0o600,
  });

  return {
    identity,
    created: true,
  };
}

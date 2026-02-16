import type { IdentityLike } from "./types.js";

export interface IdentityAdapter<TIdentity extends IdentityLike = IdentityLike> {
  generate(): TIdentity;
  parse(value: string): TIdentity;
  serialize(identity: TIdentity): string;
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
  const identityClass = mod.Ed25519KeyIdentity as unknown as {
    generate: () => IdentityLike;
    fromJSON?: (value: unknown) => IdentityLike;
    fromPem?: (pem: string) => IdentityLike;
  };

  if (typeof identityClass.fromJSON === "function") {
    return {
      generate: () => identityClass.generate(),
      parse: (value: string) => {
        try {
          return identityClass.fromJSON!(value);
        } catch {
          try {
            return identityClass.fromJSON!(JSON.parse(value));
          } catch (error) {
            throw new Error(`Invalid identity JSON: ${(error as Error).message}`);
          }
        }
      },
      serialize: (identity: IdentityLike) => {
        const toJSON = (identity as { toJSON?: () => unknown }).toJSON;
        if (typeof toJSON !== "function") {
          throw new Error("Identity serialization requires toJSON() support");
        }

        return JSON.stringify(toJSON.call(identity), null, 2);
      },
    };
  }

  if (typeof identityClass.fromPem === "function") {
    return {
      generate: () => identityClass.generate(),
      parse: (value: string) => identityClass.fromPem!(value),
      serialize: (identity: IdentityLike) => {
        const toPem = (identity as { toPem?: () => string }).toPem;
        if (typeof toPem !== "function") {
          throw new Error("Identity serialization requires toPem() support");
        }

        return toPem.call(identity);
      },
    };
  }

  throw new Error("Unsupported @icp-sdk/core/identity version");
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
    const value = await fs.readFile(input.identityPath, "utf8");
    return {
      identity: adapter.parse(value),
      created: false,
    };
  }

  const identity = adapter.generate();
  await fs.mkdir(path.dirname(input.identityPath), { recursive: true });
  await fs.writeFile(input.identityPath, adapter.serialize(identity), {
    mode: 0o600,
  });

  return {
    identity,
    created: true,
  };
}

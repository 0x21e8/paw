import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

import {
  defaultBootstrapConfigPath,
  readBootstrapConfig,
  resolveBootstrapConfig,
  writeBootstrapConfig,
} from "../dist/src/bootstrap-config.js";

test("defaultBootstrapConfigPath appends metadata suffix", () => {
  const identityPath = "/tmp/agent.pem";
  assert.equal(
    defaultBootstrapConfigPath(identityPath),
    "/tmp/agent.pem.agent-wallet.json",
  );
});

test("writeBootstrapConfig persists config with 0o600 permissions", async () => {
  const tempDir = await mkdtemp(path.join(tmpdir(), "agent-wallet-sdk-bootstrap-"));
  const configPath = path.join(tempDir, "agent-bootstrap.json");
  const expected = {
    version: 1,
    canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
    host: "http://127.0.0.1:8000",
    updatedAtNs: 123n,
  };

  await writeBootstrapConfig(configPath, expected);

  const fileStat = await stat(configPath);
  assert.equal(fileStat.mode & 0o777, 0o600);

  const loaded = await readBootstrapConfig(configPath);
  assert.deepEqual(loaded, expected);
});

test("resolveBootstrapConfig infers canister id from invite url", () => {
  const resolved = resolveBootstrapConfig({
    host: "https://icp-api.io",
    identityPath: "/tmp/agent.pem",
    inviteUrl:
      "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
  });

  assert.equal(resolved.canisterId, "ryjl3-tyaaa-aaaaa-aaaba-cai");
  assert.equal(resolved.inviteId, "inv-1");
  assert.equal(resolved.inviteSecret, "secret-1");
  assert.equal(resolved.host, "https://icp-api.io");
  assert.equal(
    resolved.bootstrapConfigPath,
    "/tmp/agent.pem.agent-wallet.json",
  );
});

test("resolveBootstrapConfig falls back to persisted canister id", () => {
  const resolved = resolveBootstrapConfig(
    {
      identityPath: "/tmp/agent.pem",
    },
    {
      version: 1,
      canisterId: "uxrrr-q7777-77774-qaaaq-cai",
      host: "https://icp-api.io",
      updatedAtNs: 100n,
    },
  );

  assert.equal(resolved.canisterId, "uxrrr-q7777-77774-qaaaq-cai");
  assert.equal(resolved.host, "https://icp-api.io");
});

test("resolveBootstrapConfig rejects canister mismatch between env and invite url", () => {
  assert.throws(
    () =>
      resolveBootstrapConfig({
        canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
        identityPath: "/tmp/agent.pem",
        inviteUrl:
          "agentwallet://invite?canister_id=uxrrr-q7777-77774-qaaaq-cai&invite_id=inv-1&invite_secret=secret-1",
      }),
    /canister id mismatch/i,
  );
});

test("resolveBootstrapConfig rejects missing canister id when invite url is legacy", () => {
  assert.throws(
    () =>
      resolveBootstrapConfig({
        identityPath: "/tmp/agent.pem",
        inviteUrl:
          "agentwallet://invite?invite_id=inv-1&invite_secret=secret-1",
      }),
    /missing canister id/i,
  );
});

test("resolveBootstrapConfig lets invite canister override persisted sidecar", () => {
  const resolved = resolveBootstrapConfig(
    {
      identityPath: "/tmp/agent.pem",
      inviteUrl:
        "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
    },
    {
      version: 1,
      canisterId: "uxrrr-q7777-77774-qaaaq-cai",
      host: "https://icp-api.io",
      updatedAtNs: 100n,
    },
  );

  assert.equal(resolved.canisterId, "ryjl3-tyaaa-aaaaa-aaaba-cai");
});

test("resolveBootstrapConfig lets explicit canister id override persisted sidecar", () => {
  const resolved = resolveBootstrapConfig(
    {
      identityPath: "/tmp/agent.pem",
      canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
    },
    {
      version: 1,
      canisterId: "uxrrr-q7777-77774-qaaaq-cai",
      host: "https://icp-api.io",
      updatedAtNs: 100n,
    },
  );

  assert.equal(resolved.canisterId, "ryjl3-tyaaa-aaaaa-aaaba-cai");
});

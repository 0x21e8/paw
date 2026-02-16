import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

import { loadOrCreateIdentity } from "../dist/src/identity.js";

test("loadOrCreateIdentity creates and persists when missing", async () => {
  const tempDir = await mkdtemp(path.join(tmpdir(), "agent-wallet-sdk-"));
  const identityPath = path.join(tempDir, "agent.json");

  const adapter = {
    generate() {
      return {
        getPrincipal() {
          return "principal-generated";
        },
        value: "generated-json",
      };
    },
    parse(value) {
      return {
        getPrincipal() {
          return "principal-loaded";
        },
        value,
      };
    },
    serialize(identity) {
      return identity.value;
    },
  };

  const first = await loadOrCreateIdentity({ identityPath, adapter });
  assert.equal(first.created, true);
  assert.equal(first.identity.value, "generated-json");

  const fileStat = await stat(identityPath);
  assert.equal(fileStat.mode & 0o777, 0o600);

  const second = await loadOrCreateIdentity({ identityPath, adapter });
  assert.equal(second.created, false);
  assert.equal(second.identity.getPrincipal(), "principal-loaded");
  assert.equal(second.identity.value, "generated-json");
});

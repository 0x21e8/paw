import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

import { loadOrCreateIdentity } from "../dist/src/identity.js";

test("loadOrCreateIdentity creates and persists when missing", async () => {
  const tempDir = await mkdtemp(path.join(tmpdir(), "agent-wallet-sdk-"));
  const identityPath = path.join(tempDir, "agent.pem");

  const adapter = {
    generate() {
      return {
        toPem() {
          return "generated-pem";
        },
        getPrincipal() {
          return "principal-generated";
        }
      };
    },
    fromPem(value) {
      return {
        toPem() {
          return value;
        },
        getPrincipal() {
          return "principal-loaded";
        }
      };
    }
  };

  const first = await loadOrCreateIdentity({ identityPath, adapter });
  assert.equal(first.created, true);
  assert.equal(first.identity.toPem(), "generated-pem");

  const fileStat = await stat(identityPath);
  assert.equal(fileStat.mode & 0o777, 0o600);

  const second = await loadOrCreateIdentity({ identityPath, adapter });
  assert.equal(second.created, false);
  assert.equal(second.identity.getPrincipal(), "principal-loaded");
});

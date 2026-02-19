import test from "node:test";
import assert from "node:assert/strict";

import { parseInviteUrl } from "../dist/src/invite-url.js";

test("parseInviteUrl parses invite id, secret, and canister id", () => {
  const parsed = parseInviteUrl(
    "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
  );

  assert.equal(parsed.canisterId, "ryjl3-tyaaa-aaaaa-aaaba-cai");
  assert.equal(parsed.inviteId, "inv-1");
  assert.equal(parsed.inviteSecret, "secret-1");
});

test("parseInviteUrl supports legacy format without canister id", () => {
  const parsed = parseInviteUrl(
    "agentwallet://invite?invite_id=inv-1&invite_secret=secret-1",
  );

  assert.equal(parsed.canisterId, undefined);
  assert.equal(parsed.inviteId, "inv-1");
  assert.equal(parsed.inviteSecret, "secret-1");
});

test("parseInviteUrl rejects invalid scheme", () => {
  assert.throws(
    () =>
      parseInviteUrl(
        "https://example.com/invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
      ),
    /agentwallet:\/\/invite/i,
  );
});

test("parseInviteUrl rejects missing invite secret", () => {
  assert.throws(
    () =>
      parseInviteUrl(
        "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1",
      ),
    /invite_secret/i,
  );
});

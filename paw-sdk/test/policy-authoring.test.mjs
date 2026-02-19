import test from "node:test";
import assert from "node:assert/strict";

import {
  draftPolicyFromNaturalLanguage,
  validatePolicySpec
} from "../dist/src/policy-authoring.js";

test("draftPolicyFromNaturalLanguage parses transfer policy with escalation", () => {
  const draft = draftPolicyFromNaturalLanguage(
    "Allow transfer to 0x1111111111111111111111111111111111111111 up to 100 and require approval above that"
  );

  assert.equal(draft.spec.rules.length, 2);
  assert.equal(draft.spec.rules[0].action, "Allow");
  assert.equal(draft.spec.rules[0].conditions[0].field, "to");
  assert.equal(draft.spec.rules[1].requireApproval, true);
});

test("draftPolicyFromNaturalLanguage parses selector restriction", () => {
  const draft = draftPolicyFromNaturalLanguage(
    "Allow contract calls to 0x2222222222222222222222222222222222222222 selector 0xabcdef12 and escalate over 500"
  );

  assert.equal(draft.spec.rules[0].conditions[0].field, "selector");
  assert.equal(draft.spec.rules[0].conditions[0].value.kind, "Text");
  assert.equal(draft.spec.rules[0].conditions[0].value.value, "0xabcdef12");
});

test("validatePolicySpec rejects duplicate rule ids", () => {
  const validation = validatePolicySpec({
    rules: [
      {
        id: "dup",
        method: "eth_sendTransaction",
        action: "Allow",
        requireApproval: false,
        conditions: []
      },
      {
        id: "dup",
        method: "eth_sendTransaction",
        action: "Allow",
        requireApproval: false,
        conditions: []
      }
    ],
    conditionSets: [],
    aggregations: []
  });

  assert.equal(validation.valid, false);
  assert.ok(validation.errors.some((error) => error.includes("duplicate rule id")));
});

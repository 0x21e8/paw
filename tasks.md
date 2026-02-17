## Taskmaster Plan: x402 Real Facilitator Parity Hard Cut

Date: 2026-02-17
Status: Proposed
Owner: agent

### Objective

Move `tests/e2e_x402_real_http.rs` to a proper payment flow where:
1. The payment retry uses canister-governed artifacts only.
2. Policy gates are the required control point before payment execution.
3. Facilitator verification/settlement behavior is realistic, deterministic, and testable.

### Why This Is Needed

Current real-http e2e still includes a local signing shortcut:
1. Payment payload is locally signed with Anvil (`eth_signTypedData_v4`) inside the test.
2. This bypasses the canister signing contract during paid retry.
3. Result: test can pass without proving policy-gated canister payment artifacts are required at execution time.

### Guardrails

1. TDD per task: add/adjust tests first, then implementation.
2. No hand-edits to `agent-wallet.did`; keep generated flow.
3. Preserve existing x402 replay and audit semantics unless the task explicitly changes them.
4. Keep changes small and commit after each task.
5. Keep `tests/e2e_main_flows.rs` x402 assertions green.

### Task List

- [x] `TM-X402-01` Baseline and Contract Clarification
  - Status:
    - Started: `2026-02-17T09:09:19Z`
    - Completed: `2026-02-17T09:10:24Z`
  - Note:
    - Added x402 facilitator verification contract baseline to `docs/design/evm-raw-transaction-execution-plan.md`, including explicit non-goal that e2e must not use hidden local signer fallback.
  - Context:
    - The canister currently emits header format `PAYMENT-SIGNATURE: x402v2:<hex>`.
    - Test facilitator currently accepts a local EIP-3009 payload path.
  - Deliverables:
    - Write a short protocol note in `docs/design/evm-raw-transaction-execution-plan.md` (or sibling design doc) that states what the facilitator must verify for this repo's x402 contract.
    - Document explicit non-goal: no hidden local signer fallback in e2e.
  - Files:
    - `docs/design/evm-raw-transaction-execution-plan.md`
    - `tasks.md`
  - Validation:
    - Docs-only task, no behavior change.

- [x] `TM-X402-02` Add Red Tests for "No Local Signing Shortcut"
  - Status:
    - Started: `2026-02-17T09:25:44Z`
    - Completed: `2026-02-17T09:26:25Z`
  - Note:
    - Added red assertions in `tests/e2e_x402_real_http.rs` that require paid retry to use canister `payment_header` and forbid local typed-data signing shortcut; validation now fails as expected before refactor.
  - Context:
    - `sign_payment_payload` path in `tests/e2e_x402_real_http.rs` bypasses canister artifacts.
  - Deliverables:
    - Add/adjust tests so paid retry must be driven by value returned from `build_x402_payment_header`.
    - Add negative assertion that fallback local signing path is not used.
  - Files:
    - `tests/e2e_x402_real_http.rs`
  - Validation:
    - `cargo test --test e2e_x402_real_http -- --ignored --nocapture --test-threads 1` fails before implementation.

- [x] `TM-X402-03` Refactor e2e Retry Path to Canister Artifact Only
  - Status:
    - Started: `2026-02-17T09:34:10Z`
    - Completed: `2026-02-17T09:38:55Z`
  - Note:
    - Replaced paid retry to submit canister `payment_header` directly and removed local typed-data signing helper path from `tests/e2e_x402_real_http.rs`.
    - Updated local API/facilitator mock contract in the same test to consume canister header semantics and execute Anvil settlement via ERC-20 transfer without local `eth_signTypedData_v4` fallback.
  - Context:
    - Retry helper currently builds base64 payload from local typed-data signing.
  - Deliverables:
    - Replace retry helper with one that takes canister `payment_header` directly.
    - Remove local typed-data signing and related helper functions from this test.
  - Files:
    - `tests/e2e_x402_real_http.rs`
    - `tasks.md`
  - Validation:
    - `cargo test --test e2e_x402_real_http -- --ignored --nocapture --test-threads 1`

- [x] `TM-X402-04` Facilitator Verify/Settle Realism Upgrade
  - Status:
    - Started: `2026-02-17T09:42:11Z`
    - Completed: `2026-02-17T09:45:35Z`
  - Note:
    - Hardened `tests/e2e_x402_real_http.rs` facilitator mock contract: `/verify` now deterministically rejects missing/malformed canister headers and unsupported capability tuples.
    - Added `/settle` dependency on prior successful `/verify` for the exact same request artifacts via a one-shot verified-request cache, returning explicit `unverified_payment` on direct/unverified settle attempts.
    - Extended real-http scenario assertions to prove negative paths return explicit `BAD_REQUEST` and keep recipient token balance unchanged before valid paid retry settlement.
  - Context:
    - Facilitator mock currently trusts client-provided payload shape.
  - Deliverables:
    - Make `/verify` reject malformed/missing canister header format.
    - Make `/settle` depend on successful verification inputs and preserve deterministic errors.
    - Keep actual token transfer on Anvil as settlement source of truth.
  - Files:
    - `tests/e2e_x402_real_http.rs`
  - Validation:
    - Positive path settles and updates token balance.
    - Negative path returns explicit `BAD_REQUEST` and no balance change.

- [x] `TM-X402-05` Policy Gate Proving Tests (Critical)
  - Status:
    - Started: `2026-02-17T09:48:12Z`
    - Completed: `2026-02-17T09:51:20Z`
  - Note:
    - Added `tests/e2e_x402_real_http.rs` assertions proving `build_x402_payment_header` is blocked pre-approval when policy escalation requires human approval.
    - Added nonce replay scenario in the real-http flow by submitting a second request and reusing the first request nonce, asserting deterministic `x402_nonce_replay`.
    - Strengthened audit assertions to prove policy/approval events precede the final `x402_paid_and_delivered` terminal transition event.
  - Context:
    - User intent: policy checks must be the required step for payment execution.
  - Deliverables:
    - Add scenario proving payment cannot proceed before required approval.
    - Add scenario proving replay/nonce protections still block invalid retries.
    - Ensure audit trail includes policy allow/approval and final payment terminal event.
  - Files:
    - `tests/e2e_x402_real_http.rs`
    - optionally `tests/e2e_main_flows.rs` for shared assertions
  - Validation:
    - `cargo test --test e2e_x402_real_http -- --ignored --nocapture --test-threads 1`
    - `cargo test --test e2e_main_flows -- --nocapture`

- [x] `TM-X402-06` SDK Engine Alignment (If Needed by New Contract)
  - Status:
    - Started: `2026-02-17T10:08:14Z`
    - Completed: `2026-02-17T10:09:48Z`
  - Note:
    - Updated `agent-wallet-sdk/src/x402-engine.ts` to enforce canonical canister payment header format (`PAYMENT-SIGNATURE: x402v2:<hex>`) before retry; malformed headers now fail closed and are reported as facilitator payment failures.
    - Added `Payment-Response` / `X-Payment-Response` fallback extraction to keep SDK result reporting aligned with the real-http e2e contract.
    - Expanded `agent-wallet-sdk/test/x402-engine.test.mjs` coverage for canonical retry header passthrough, response-header fallback, and malformed-header rejection/reporting behavior.
  - Context:
    - `agent-wallet-sdk/src/x402-engine.ts` must mirror the same payment-header semantics as e2e.
  - Deliverables:
    - Update SDK retry header behavior to the canonical payment-header contract.
    - Add/adjust unit tests in `agent-wallet-sdk/test/x402-engine.test.mjs`.
  - Files:
    - `agent-wallet-sdk/src/x402-engine.ts`
    - `agent-wallet-sdk/test/x402-engine.test.mjs`
  - Validation:
    - `cd agent-wallet-sdk && npm test`

- [x] `TM-X402-07` Full Validation and Hardening Gate
  - Status:
    - Started: `2026-02-17T10:10:27Z`
    - Completed: `2026-02-17T10:12:18Z`
  - Note:
    - Full validation gate passed on this branch:
      - `cargo fmt --all -- --check` ✅
      - `cargo clippy --all-targets --all-features -- -D warnings` ✅
      - `cargo test --all-targets --all-features` ✅
      - `cargo test --test e2e_x402_real_http -- --ignored --nocapture --test-threads 1` ✅
    - No additional hardening changes were required beyond TM-X402-04..06 behavior/test updates.
  - Context:
    - Need confidence no regressions in policy, x402 parsing, or signing boundaries.
  - Deliverables:
    - Run full backend validation gate and ignored real-http e2e.
    - Record final command results in commit message/body notes.
  - Validation:
    - `cargo fmt --all -- --check`
    - `cargo clippy --all-targets --all-features -- -D warnings`
    - `cargo test --all-targets --all-features`
    - `cargo test --test e2e_x402_real_http -- --ignored --nocapture --test-threads 1`

### Commit Boundaries

1. Commit A: `TM-X402-01` + `TM-X402-02`
2. Commit B: `TM-X402-03`
3. Commit C: `TM-X402-04` + `TM-X402-05`
4. Commit D: `TM-X402-06` (only if SDK changes are needed)
5. Commit E: `TM-X402-07` (validation and cleanup)

### Task Execution Template

For each task:
1. Set status in this section (`[ ]` -> `[x]`) and note start timestamp.
2. Add failing test(s) or explicit failure expectation.
3. Implement minimum code to pass.
4. Run scoped tests first, then broader suite.
5. Commit with `TM-X402-0N` tag in commit subject.
6. Record any deviation/risk directly under the task as a short note.

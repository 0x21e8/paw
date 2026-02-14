# Learnings

## 2026-02-14 - V1 request lifecycle baseline

- Context: Implemented `docs/design/V1-plan.md` on top of the starter canister template.
- Learning: Keeping all transition enforcement in the domain model (`AgentWalletRequest::transition_to`) and routing every mutation path through one helper (`transition_request`) made it straightforward to guarantee deterministic status behavior and deterministic `invalid_transition::*` reason codes.
- Root cause addressed: Transition logic duplicated across handlers can drift and produce inconsistent error codes.
- Practical solution: Single transition matrix in `src/domain/request.rs`, one transition executor in `src/lib.rs`, and tests that assert exact reason code strings.

- Context: V1 policy needed both fail-closed behavior and escalation flow.
- Learning: Default deny + deny precedence can coexist with escalation by treating escalation as an allow-class action with stricter precedence ordering (`DENY` > `ESCALATE` > `AUTO_APPROVE`).
- Root cause addressed: A pure allow/deny model cannot represent `PendingApproval` without overloading deny semantics.
- Practical solution: `PolicyRuleAction::{Deny, Escalate, AutoApprove}` with deterministic first-match-per-action selection and explicit reason code rendering.

- Context: Pre-commit and validation require PocketIC integration tests.
- Learning: In this environment, integration tests passed reliably when `POCKET_IC_BIN` is unset (letting `pocket-ic` manage its server binary), but failed when explicitly setting `POCKET_IC_BIN` to local binaries due server bind panic (`Failed to bind PocketIC server to address 127.0.0.1:0`).
- Root cause observed: Explicitly forced PocketIC server binary path behaved differently than the managed default binary path flow.
- Practical solution: Run integration tests without forcing `POCKET_IC_BIN` until the environment-specific binding issue is resolved.

## 2026-02-14 - Stable memory persistence across upgrades

- Context: V1 request state was initially heap-backed and disappeared after canister upgrades.
- Learning: Moving request storage to `ic-stable-structures` (`StableBTreeMap` + `StableCell`) with dedicated `MemoryId`s made lifecycle data survive upgrades without custom pre/post-upgrade serialization.
- Root cause addressed: `thread_local` heap state is reset on canister upgrade unless state is explicitly persisted.
- Practical solution: Persist requests, audit trails, pending approvals, approvers, and request counters in stable memory via `MemoryManager<DefaultMemoryImpl>` and validate with an upgrade integration test.

## 2026-02-14 - V2 signing/callback finalization invariants

- Context: Implemented V2 execution path (`get_signed_payload`, tx hash callback, finality callback) with replay guards and spend-hold lifecycle.
- Learning: Treating signed payload generation as the explicit boundary from `Approved -> Processing` keeps callback validation simple because all callback logic can enforce one invariant entry state (`Processing`).
- Root cause addressed: Without an explicit execution state boundary, callback acceptance rules become ambiguous and produce inconsistent transition failures.
- Practical solution: Add `Processing`, `Confirmed`, and `Cancelled` statuses; perform preflight before signing; transition through a single transition helper that also enforces spend-hold reserve/release side effects.

- Context: V2 needs deterministic replay handling for both request submissions and callbacks.
- Learning: Separate replay indexes for request dedup keys and tx hashes avoid coupling replay semantics and make reason-code behavior predictable.
- Root cause addressed: Shared replay tracking across different identity domains (`dedup_key` vs `tx_hash`) risks false positives and weak auditability.
- Practical solution: Keep `dedup_index` keyed by `(caller, dedup_key)` and `tx_hash_index` keyed by `tx_hash`, emit deterministic rejection reason codes, and assert these paths in unit and PocketIC tests.

## 2026-02-14 - V3 buyer-side x402 exact flow

- Context: Implemented `docs/design/V3-plan.md` with strict `PAYMENT-REQUIRED` parsing, x402 policy checks, facilitator capability gating, and x402 terminal states.
- Learning: Parsing `PAYMENT-REQUIRED` through a generic JSON value first (instead of directly deserializing into typed structs) makes missing-field and malformed-value failures deterministic enough to preserve strict reason-code invariants.
- Root cause addressed: Direct serde decode errors are not stable enough for deterministic error-code contracts.
- Practical solution: Manual field extraction with explicit per-field reason codes (`x402_missing_required_field::<field>`, `x402_invalid_amount_encoding`, `x402_invalid_version`) before route selection.

- Context: V3 introduces a second execution branch that still depends on V2 spend-hold and replay guarantees.
- Learning: Reusing the existing `transition_request` helper and expanding `RequestStatus::is_terminal` for `PaidAndDelivered`/`PaymentFailed` preserved hold-release behavior without duplicating lifecycle side effects.
- Root cause addressed: Separate transition code paths for x402 and tx execution can silently diverge on reserve/release invariants.
- Practical solution: Keep one transition executor, add x402-only statuses to the same transition matrix, and add a dedicated replay index for x402 result submissions keyed by `submission_id`.

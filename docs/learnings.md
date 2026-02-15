# Learnings

## 2026-02-15 - Forcing `POCKET_IC_BIN` in pre-commit can deadlock test startup

- Context: `cargo test` passed consistently when PocketIC binary resolution was left to the `pocket-ic` crate, but pre-commit intermittently hung after forcing `POCKET_IC_BIN` to a discovered binary path.
- Learning: In this environment, forcing `POCKET_IC_BIN` can trigger PocketIC startup failures (`Failed to bind PocketIC server to address 127.0.0.1:0`), and `pocket-ic` 12.0.0 then waits indefinitely for a port file that never gets populated.
- Root cause addressed: Hook-level binary forcing introduced an unstable startup path that does not occur in the crate’s default binary-resolution flow.
- Practical solution: Update `.githooks/pre-commit` to run integration tests without overriding `POCKET_IC_BIN` (unless the user explicitly sets it), and keep only a basic executable validation when `POCKET_IC_BIN` is provided.

## 2026-02-15 - P0 main-flow e2e matrix completes quickly with actor helpers

- Context: Extended `tests/e2e_main_flows.rs` from one scenario to the full planned P0 matrix for V1/V2/V3.
- Learning: A thin `E2eEnv` + `AgentDriver` abstraction is enough to scale scenario count quickly without introducing a separate test framework or duplicating setup boilerplate.
- Root cause addressed: Earlier coverage had strong API-level integration tests but limited cross-step, multi-actor scenarios in one run.
- Practical solution: Add reusable helpers for approval decisions, tx callbacks, and x402 request/header/result flow; keep deterministic fixtures and assert both status progression and audit/reason-code evidence per scenario.

## 2026-02-15 - First actor-driven e2e scenario caught by design-doc drift

- Context: `docs/design/e2e-test-plan.md` still described older `tests/v1_*`/`v2_*`/`v3_*` suites while the working tree had moved to policy-focused integration files.
- Learning: E2E planning docs should track the current on-disk suite names and explicitly separate API-invariant coverage from true actor-orchestrated end-to-end coverage.
- Root cause addressed: Coverage confidence can be overstated when integration tests verify isolated APIs but no single scenario exercises `PendingApproval -> Approved -> Processing -> Confirmed` with spoof rejection and audit checks in one run.
- Practical solution: Added `tests/e2e_main_flows.rs` with `e2e_v1_v2_escalate_approve_spoof_rejected_then_confirmed` and updated `docs/design/e2e-test-plan.md` to mark this as landed and list the remaining P0/P1 scenarios.

## 2026-02-15 - Multi-policy hard-cut strategy to avoid policy debt

- Context: Planned migration from a global single-policy model to a multi-policy engine.
- Learning: For this repo stage, the lowest-debt path is a hard cut: remove old policy endpoints and old policy structs instead of adding compatibility shims that preserve legacy assumptions.
- Root cause addressed: The old global-policy API and model cannot cleanly represent per-agent multi-policy binding, condition sets, and deterministic race-safe policy governance.
- Practical solution: Define a new policy DSL and storage surface (`PolicyHead` + immutable version snapshots + agent bindings), enforce stale-base rejection on policy-change approval, and route all request evaluation through binding-resolved policy sets.

## 2026-02-14 - x402 hardening + policy governance closure

- Context: Implemented consolidated review-tasklist security and architecture gaps across x402 boundaries, policy governance, and replay retention.
- Learning: x402 boundary controls are most reliable when size checks happen at API ingress (before parse/state transitions), timeout semantics are persisted from parsed routes, and nonce replay protection is enforced in stable storage keyed by caller identity.
- Root cause addressed: Unbounded/unchecked x402 payload fields, dropped `maxTimeoutSeconds` semantics, and missing nonce replay index left avoidable abuse paths.
- Practical solution: Added deterministic x402 field-size guards, persisted `max_timeout_seconds` in request context, rejected expired header builds (`x402_timeout_exceeded`), and added stable nonce replay index (`x402_nonce_replay`).

- Context: Policy was static/default and not governable through approval workflow.
- Learning: A minimal governance model can stay deterministic by treating policy changes as explicit pending records that approvers decide, while storing immutable version snapshots separately from mutable “current policy” state.
- Root cause addressed: `current_policy()` always returned `Policy::default()` with no request/approval/version history APIs.
- Practical solution: Added controller-submitted policy change requests, approver decision endpoint, stable current-policy cell + immutable policy-version map, and query APIs for current/pending/version listings.

- Context: Dedup/replay indexes were unbounded and effectively permanent.
- Learning: Lazy TTL eviction on read/write paths keeps replay protections effective while preventing perpetual lockout and index growth.
- Root cause addressed: Dedup, tx-hash replay, x402 result submission, and x402 nonce indexes never expired entries.
- Practical solution: Converted replay indexes to timestamped entries with bounded retention windows and lazy expiry semantics in lookup/record helpers.

- Context: Integration test harness setup was duplicated across V1-V4 suites.
- Learning: Shared PocketIC setup/loader/call helpers reduce maintenance drag and make future coverage additions faster and less error-prone.
- Root cause addressed: Repeated wasm build/loading and canister bootstrapping logic across integration files.
- Practical solution: Introduced `tests/support/mod.rs` and refactored all integration suites to consume shared helpers.

## 2026-02-14 - Enforced registered-agent gate + real signing semantics

- Context: Follow-up hardening after onboarding landed, to activate principal registry enforcement and replace hash placeholders with real signatures.
- Learning: Enforcing `AgentStatus::Active` directly on submit/sign/callback/x402-result paths closes a large policy gap, but requires every integration test harness to explicitly seed agent registration before exercising request lifecycle APIs.
- Root cause addressed: Request and callback APIs were still callable by unregistered/suspended principals despite onboarding state machines and `agent_not_active` reason-code contract existing in design.
- Practical solution: Add centralized active-agent guards (`AGENT_NOT_ACTIVE`) plus authorization audit events on request-bound paths, and extend PocketIC fixtures to register agents through controller-managed APIs.

- Context: Previous “signature” fields were deterministic hashes, not cryptographic signatures.
- Learning: Using management-canister ECDSA signing (`sign_with_ecdsa`) preserves canister custody semantics, but local/PocketIC environments can vary in available key names.
- Root cause addressed: Hash-based placeholders did not satisfy canister-signing semantics and could mislead downstream verification assumptions.
- Practical solution: Sign SHA-256 message digests with secp256k1 via management canister, derive keys per agent principal path, and try known IC key-name variants (`key_1`, `test_key_1`, `dfx_test_key`) for environment compatibility.

- Context: x402 submission replay indexing was globally keyed and written before state validation.
- Learning: Idempotency keys are safest when namespaced by operation identity and only persisted after request state admissibility checks.
- Root cause addressed: Global keying caused cross-request collisions; pre-validation writes could permanently burn IDs on malformed/out-of-order attempts.
- Practical solution: Scope x402 replay keys to `(caller, request_id, submission_id)`, probe replay first, validate lifecycle state, then persist.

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

## 2026-02-14 - E2E planning gap between integration and full flow confidence

- Context: Investigated main flows to plan e2e coverage across V1/V2/V3.
- Learning: Existing PocketIC integration tests are strong for canister API invariants, but they do not yet model agent-runtime orchestration across HTTP 402 retry boundaries as a single end-to-end scenario.
- Root cause addressed: Current tests mostly chain canister calls directly, which underrepresents boundary behavior expected by shaping requirement R0 (end-to-end buyer flow).
- Practical solution: Add a dedicated e2e harness (`tests/e2e_main_flows.rs` + support module) that combines role-based drivers, HTTP mocks for protected resource/facilitator behavior, and full-lifecycle assertions for statuses, reason codes, and audit evidence.

## 2026-02-14 - Agent onboarding needs principal-bound invite semantics

- Context: Drafted the missing Flow D onboarding path (`create_agent` + invite/claim).
- Learning: For ICP principal-based identities, invite flows are safest when claim is always bound to `caller()` and optional `expected_principal`, with one-time secret hash verification and explicit invite terminal states.
- Root cause addressed: A placeholder onboarding flow without deterministic invite/agent states leaves identity ownership and replay behavior ambiguous.
- Practical solution: Define separate `InviteStatus` and `AgentStatus` state machines, gate management APIs by canister controller checks (no explicit admin role), add deterministic reason codes for invite/claim failures, and introduce a staged rollout with `AuthMode::Open` then `AuthMode::RequireRegisteredAgent`.

- Context: Open onboarding governance questions needed concrete defaults for implementation.
- Learning: Separating controller management from approver authority by default, requiring `invite_id + invite_secret` for claim, and preserving read-only historical access after revocation yields a clean least-privilege and auditability posture without blocking incident analysis.
- Root cause addressed: Leaving these decisions unresolved introduces inconsistent expectations across API, tests, and operational runbooks.
- Practical solution: Encode decisions directly in `docs/design/agent-onboarding-invite-plan.md` and align implementation tests with the same defaults.

## 2026-02-14 - Controller-managed onboarding implementation

- Context: Implemented Flow D onboarding endpoints (`create_agent`, `create_agent_invite`, `claim_agent_invite`, suspend/activate/revoke, and query/list methods).
- Learning: Keeping controller authorization explicit at API boundaries and pushing invite/agent transition legality into dedicated domain transitions keeps error behavior deterministic while minimizing role complexity.
- Root cause addressed: Previous caller-only request flow lacked explicit agent identity lifecycle and left invite replay/expiry semantics undefined.
- Practical solution: Add stable maps and counters for agents/invites, enforce hashed one-time invite secrets with lazy expiry transitions, and validate with both unit coverage and PocketIC integration tests.

## 2026-02-14 - Candid generation should be extracted from Wasm, not host-side Rust exports

- Context: Reworked `.did` generation automation after onboarding changes expanded the API surface.
- Learning: The current recommended ICP flow is to expose `ic_cdk::export_candid!()` in the canister and generate the `.did` by extracting from the compiled Wasm (`candid-extractor`), which avoids host-only export paths drifting from the real deployed interface.
- Root cause addressed: Host-side generation with `candid::export_service!()` and custom binaries can produce stale or empty interfaces when macro placement or host build paths drift.
- Practical solution: Add `ic_cdk::export_candid!()` in `src/lib.rs`, generate with `./scripts/generate-candid.sh backend agent-wallet.did`, and run that script from `.githooks/pre-commit`.

## 2026-02-15 - Multi-policy engine hard cut implementation

- Context: Implemented `docs/design/multi-policy-engine-implementation-plan.md` as a breaking change over the legacy single-policy flow.
- Learning: The cleanest migration was to hard-separate policy state into new stable-memory IDs (`30-35`) and remove reads from legacy policy cells/maps entirely, which prevented decode compatibility issues and simplified reasoning about active head/version invariants.
- Root cause addressed: Reusing old stable structures for materially different policy records would couple rollout safety to decode compatibility and legacy migration edge cases.
- Practical solution: Introduce `PolicyHead` + immutable `PolicyVersionRecord` + explicit `AgentPolicyBinding` maps in `src/state/store.rs`, and route all request evaluation through `load_active_policy_specs` + `evaluate_policy_specs`.

- Context: Spend-window controls needed deterministic reserve/settle/release behavior and replay safety.
- Learning: Tying spend-window bucket keys to request creation time (not callback time) provided deterministic bucket identity across status transitions and avoided drift between reserve and terminal adjustments.
- Root cause addressed: Using transition callback timestamps for bucketing can shift requests across windows and break reserve-release accounting.
- Practical solution: Reserve at `Approved`, settle on `Confirmed|PaidAndDelivered`, release on other terminal states, and key aggregates as `policy_id::aggregation_id::group_key::bucket_start_ns`.

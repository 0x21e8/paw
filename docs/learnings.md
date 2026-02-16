# Learnings

## 2026-02-16 - Owner-scoped policy creation must validate both identity and wallet delegation links

- Context: Implemented owner-or-delegated-agent policy creation with inactive-by-default delegated drafts and owner-only lifecycle actions.
- Learning: Delegation checks are safer when they require both an active agent record and an active wallet link owned by the target policy owner; either signal alone is insufficient.
- Root cause addressed: Controller-only creation and principal-only checks allowed policy creation without proving owner-account linkage in the wallet model.
- Practical solution: Add a centralized guard that validates owner account existence, wallet-agent linkage, and active status, then persist policy provenance (`created_by`, `created_by_delegated_agent`) to support deterministic lifecycle and UI handling.

## 2026-02-16 - SDK reliability improves with explicit actor injection and variant normalization

- Context: Added a new `agent-wallet-sdk` TypeScript package and OpenClaw-compatible skill/CLI scaffolding.
- Learning: Keeping canister transport injectable (`actor` / `createActor`) while centralizing Candid option/variant normalization in one client layer makes SDK tests deterministic and avoids framework-specific parsing drift.
- Root cause addressed: Without a single normalization boundary, each helper (`x402`, transfer, callbacks) would re-implement variant parsing and produce inconsistent status/decision handling.
- Practical solution: Introduce `AgentWalletCanisterClient` as the only Candid translation layer, test it directly, and keep higher-level engines (`X402PaymentEngine`, EVM actions, skill CLI) on normalized SDK types.

## 2026-02-16 - Wallet invite operations should stay agent-named while becoming wallet-scoped

- Context: Added wallet-owner invite lifecycle UX and secret handling improvements while preserving existing API naming.
- Learning: Keeping `create_agent_invite`/`claim_agent_invite` as the canonical methods avoids API churn, but the payload must carry `wallet_id` and owner-scoped listing (`list_my_agent_invites`) to support practical wallet onboarding.
- Root cause addressed: Introducing parallel wallet-invite endpoint names created unnecessary surface-area duplication and client confusion without adding capability.
- Practical solution: Keep agent-named endpoints, make wallet linkage explicit through `CreateAgentInviteInput.wallet_id`, add owner-scoped invite lifecycle query, and harden frontend secret UX with copy-once plus timed redaction.

## 2026-02-16 - Default-wallet signup and wallet-id derivation require invite-linked agent binding

- Context: Implemented onboarding alignment from `docs/design/multitenant-user-wallet-plan.md` where signup auto-creates a default wallet, wallet creation no longer asks for agent principal, and signing/address derivation is wallet-id based.
- Learning: When wallets are created before agent identity is known, request execution must fail closed on unlinked wallets and agent-linking must happen through a wallet-scoped invite flow that can also bind already-registered agent principals.
- Root cause addressed: Existing flow coupled wallet creation and key derivation to `agent_principal`, forcing awkward UX and breaking when the principal is unavailable at creation time.
- Practical solution: Make `AgentWallet.agent_principal` optional, auto-create a default wallet in `register_user`, derive keys by `wallet_id`, and allow `create_agent_invite`/`claim_agent_invite` wallet linkage while preserving deterministic ownership and policy checks.

## 2026-02-15 - PR5-PR8 wallet hard-cut requires wallet-scoped keys plus frontend context bootstrap

- Context: Implemented slices PR5 through PR8 of `docs/design/multitenant-user-wallet-plan.md`.
- Learning: Even when agent principals are unique in current flows, replay/rate-limit/spend-window controls should still key by `wallet_id` to keep isolation stable if wallet-agent mappings evolve later.
- Root cause addressed: Several controls were keyed by agent/caller principal, and frontend remained bound to legacy principal-scoped APIs and agent-first navigation.
- Practical solution: Rekey dedup/x402 replay/rate-limit/spend-window logic to wallet scope, add wallet request listing and signup-policy query APIs, introduce invite-aware frontend bootstrap with persistent wallet selector context, and remove deprecated `get_agent_by_principal`/`list_agents` API surface before regenerating Candid/frontend declarations.

## 2026-02-15 - PR4 request authorization must resolve owner from `request.wallet_id`

- Context: Implemented slice 4 of `docs/design/multitenant-user-wallet-plan.md` (wallet-scoped authorization across signing, callbacks, x402 result/header flow, and request reads).
- Learning: Authorizing request actions via `request.agent_principal == caller` is unsafe in a multitenant model because wallet owners can assign agent principals that are not the owner; this creates cross-tenant action capability if ownership is not re-validated from wallet state.
- Root cause addressed: Request actor checks and signing-principal resolution were caller-principal based, not wallet-owner based, and `get_request` query lacked tenant ownership enforcement.
- Practical solution: Resolve request ownership from `request.wallet_id`, enforce wallet-owner checks on request mutating/read endpoints (with controller read override), keep active-agent guard bound to the wallet agent principal, and resolve ECDSA signing tuple from the request wallet record.

## 2026-02-15 - PR3 request ownership must bind at wallet-ingress, not caller principal

- Context: Implemented slice 3 of `docs/design/multitenant-user-wallet-plan.md` (wallet-explicit request model).
- Learning: Once `wallet_id` becomes the request identity key, ownership and active-status checks must run before any policy/dedup/rate-limit logic to avoid principal-based ambiguity.
- Root cause addressed: Request creation still assumed `caller -> active agent -> policy binding`, which breaks when one user owns multiple wallets and the submitting caller is not the wallet agent principal.
- Practical solution: Require `wallet_id` on submit DTOs, enforce `ensure_active_wallet_owner` on ingress, persist `wallet_id` and `submitted_by` on `AgentWalletRequest`, and resolve policy binding via `wallet.agent_principal`.

## 2026-02-15 - Principal-keyed indexing and signer derivation implicitly force single-tenant behavior

- Context: Scoped changes for enabling many human users with many wallets per user.
- Learning: In ICP canister designs, tenant assumptions can be encoded indirectly through index keys and ECDSA derivation path inputs, even when APIs look generic.
- Root cause addressed: This codebase keyed agent lookup as `principal -> single agent_id` and derived signing keys from principal only, which collapses many-wallet ownership into one wallet/address per principal.
- Practical solution: Move to wallet-scoped request identity (`wallet_id`), owner->many-wallet indexes, and wallet-id-based derivation paths for signing/address derivation.

## 2026-02-15 - PocketIC and async e2e harnesses must avoid nested Tokio runtimes

- Context: Added `tests/e2e_x402_real_http.rs` with real HTTP + local-chain execution plus PocketIC canister assertions.
- Learning: Running PocketIC setup inside `#[tokio::test]` can panic with nested runtime errors (`Cannot start a runtime from within a runtime`).
- Root cause addressed: PocketIC internally starts its own runtime; wrapping full scenario orchestration in an outer async runtime creates a runtime-in-runtime conflict.
- Practical solution: Keep top-level tests synchronous (`#[test]`), create an explicit Tokio runtime for HTTP/network calls, and keep PocketIC lifecycle calls outside async runtime contexts.

## 2026-02-15 - Deploy backend via explicit `icp canister install --args` flow

- Context: Local deploy needed reliable backend `InitArgs` handling (`service : (InitArgs) -> { ... }`) while frontend can deploy with standard `icp deploy`.
- Learning: With `icp-cli` `0.1`, `icp deploy` does not accept per-canister args flags, so backend initialization is safest when handled explicitly via `icp canister install --args`.
- Root cause addressed: Backend first install requires non-anonymous `approvers`, and later upgrades require a different argument type (`post_upgrade` expects `opt RuntimeConfigInput`), so a single implicit deploy path is brittle.
- Practical solution: Add `scripts/deploy-local.sh` to create canisters, deploy frontend, then install backend in `auto` mode with `InitArgs` on first install and `(null)` on upgrades by default.

## 2026-02-15 - Post-await state must be revalidated before persistence in async canister flows

- Context: Hardened `get_signed_payload` and `build_x402_payment_header` against stale async writes.
- Learning: In canister async handlers, reading mutable request state before an `await` and persisting it afterward can resurrect terminalized requests if the state changed during the await window.
- Root cause addressed: Stale pre-await snapshots were being written back after signing, which could overwrite a newer terminal status.
- Practical solution: Move post-sign persistence into guarded helpers that re-fetch current state, enforce `Approved` preconditions, and fail closed if status changed.

## 2026-02-15 - Centralized runtime config reduces security drift across environments

- Context: Added environment-configurable runtime settings for x402 and replay behavior.
- Learning: Security-sensitive constants (network allowlists, retention windows, payload limits, key candidates) become drift-prone when duplicated across modules as literals.
- Root cause addressed: x402 network validation and replay windows were not consistently driven by a single configuration source.
- Practical solution: Introduce persisted `RuntimeConfig` in stable memory, set from init args with validation, and wire x402 network selection, field-size limits, ECDSA key candidates, and replay TTL lookups to that object.

## 2026-02-15 - ICP security skill needs explicit Rust canister deep checks

- Context: Expanded the existing `icp-security-review` skill with a dedicated Rust-focused review pass.
- Learning: A generic ICP checklist misses recurring Rust canister failure modes unless they are explicitly called out (borrow-across-`await`, panic-prone callbacks, arithmetic safety, endpoint surface drift, and `unsafe` hotspots).
- Root cause addressed: Review quality varied when Rust-specific concerns were implied but not operationalized in the skill workflow.
- Practical solution: Add Rust-specific workflow steps, Rust red flags, and a deep-dive control section with concrete triage `rg` patterns.

## 2026-02-15 - ICP security review baseline synthesized from DFINITY security docs

- Context: Built an `icp-security-review` skill from all markdown files under `docs/building-apps/security` in `dfinity/portal`.
- Learning: ICP reviews miss high-impact issues when checklists are not explicitly organized around ICP-specific failure modes (certified queries, inter-canister async traps/reentrancy, upgrade/timer/stable-memory hazards, outcall determinism, governance decentralization, and cycles-drain controls).
- Root cause addressed: Security reviews were likely to be inconsistent and reviewer-dependent without a standardized ICP-tailored control map.
- Practical solution: Created a workflow-driven skill with a source-mapped control reference so reviews consistently collect evidence, prioritize exploitable findings, and include remediation plus validation tests.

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

## 2026-02-15 - P1 security hardening for x402 policy context, input limits, audit pagination, and agent abuse controls

- Context: Implemented P1 hardening tasks from `tasks.md` across policy evaluation, request APIs, runtime config, and stable-state controls.
- Learning: Treating x402 policy fields as first-class evaluation context (`PolicyEvalContext { tx, x402 }`) lets mixed tx/x402 policy rules stay deterministic while preserving fail-closed behavior whenever x402 context is absent.
- Root cause addressed: Previous policy evaluation only read tx fields, so x402 conditions were silently non-functional and could not enforce resource/network/asset/payee/amount guardrails.
- Practical solution: Add explicit `FieldSource::X402` field resolution, pass x402 context into x402 request evaluation, and cover Eq/In/NotIn/Lte/Gte plus missing-context deny behavior with unit and e2e tests.

- Context: Non-x402 user-controlled strings and IDs previously had no centralized size limits, and abusive agents could drive expensive flows repeatedly.
- Learning: Combining runtime-configured byte limits with stable per-agent usage windows gives one place to tune abuse resistance without patching business logic.
- Root cause addressed: Unbounded string inputs increase cycles/storage risk, and missing per-agent throttling allows burst abuse against policy/signing/x402 paths.
- Practical solution: Introduce `validate_field_size` for non-x402 boundaries, add configurable limits and trusted facilitator capability registry to `RuntimeConfig`, persist per-agent rate windows in stable memory, and enforce request-rate + active-request ceilings before expensive operations.

## 2026-02-15 - P2 maintainability and reliability hardening for schema lifecycle, request-path reuse, and policy-binding canonicalization

- Context: Implemented P2 tasks from `tasks.md` covering schema versioning, upgrade reliability, handler deduplication, pagination consistency, and binding/error-mapping consolidation.
- Learning: Introducing an explicit stable schema version cell plus deterministic migrations makes policy/binding model transitions auditable and safer than relying on implicit stable-structure initialization.
- Root cause addressed: Without explicit schema lifecycle state, upgrades that reshape authority paths (for example, legacy `AgentRecord.policy_binding`) can leave ambiguous or partially migrated runtime behavior.
- Practical solution: Add `SCHEMA_VERSION` stable state with `ensure_schema_version()` and migrate legacy per-agent binding fields into authoritative `AgentPolicyBinding` records while clearing legacy fields.

- Context: Request submission and actor-authorization logic had duplicated implementations across standard and x402 paths.
- Learning: Reusing a single request-creation pipeline and a single auth-rejection audit guard preserves deterministic reason codes while shrinking surface area for divergence bugs.
- Root cause addressed: Copy-pasted policy-load mapping, dedup/audit logic, and unauthorized-caller checks can drift over time and cause path-specific behavior regressions.
- Practical solution: Extract `create_request_with_policy`, `ensure_request_actor_with_audit`, and shared pagination resolution (`api::pagination::resolve_pagination`), then route both request paths and list/query handlers through those helpers with regression coverage.

## 2026-02-15 - PR1 multitenant onboarding foundation (users, wallets, signup invites)

- Context: Implemented the first slice of `docs/design/multitenant-user-wallet-plan.md` without changing the existing request submission/signing flow yet.
- Learning: Making `register_user` idempotent by returning the existing `HumanUser` record eliminates invite-consumption edge cases and keeps client retries deterministic under network retries.
- Root cause addressed: A strict "already registered" error path complicates retry semantics and risks unnecessary support burden when frontends retry onboarding calls.
- Practical solution: Add principal-indexed user lookup in stable storage and short-circuit second registration attempts to the persisted user record.

- Context: Signup invite codes needed to be secure and operationally manageable before wallet self-service could be opened safely.
- Learning: Separate signup-invite records (`code_hash` at rest, status machine, optional expiry) from agent invites to avoid overloading old onboarding semantics and to keep controller governance explicit.
- Root cause addressed: Reusing existing agent invite storage would conflate old controller-managed agent creation with new human-user admission control.
- Practical solution: Introduce dedicated stable maps/indexes/counters for user signup invites (including hash index and pending index), plus controller-only create/revoke/list APIs and runtime gating via `require_signup_invite_code`.

## 2026-02-15 - PR2 wallet-scoped derivation and deterministic EVM address persistence

- Context: Implemented slice 2 of `docs/design/multitenant-user-wallet-plan.md` to make wallet identity affect both ECDSA derivation and wallet address assignment.
- Learning: For multitenant ICP wallets, deriving addresses/signatures from `(owner_principal, agent_principal)` is the minimal deterministic boundary that prevents same-owner multi-wallet key collisions.
- Root cause addressed: Principal-only derivation and empty `evm_address` persistence meant wallet records had no deterministic on-chain identity and could collapse keyspace across wallets.
- Practical solution: Add shared wallet derivation-path helpers, derive and persist `evm_address` at wallet creation via `ecdsa_public_key`, and route signing through the same tuple-based derivation helper.
- Context: Bringing `k256` for SEC1 decompression initially broke wasm test builds.
- Learning: `k256` default features pull `std`/RNG dependencies that fail on `wasm32-unknown-unknown` without JS entropy wiring.
- Root cause addressed: Default `k256` feature set transitively enabled `getrandom` behavior incompatible with this canister target.
- Practical solution: Pin `k256` with `default-features = false` and enable only `arithmetic`, which is sufficient for SEC1 public-key decode + uncompressed point export in canister builds.

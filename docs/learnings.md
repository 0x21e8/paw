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

# Backend Best Practices

Rules and conventions for contributing to the Agent Wallet ICP canister backend (`src/`).

---

## 1. Architecture & Layer Boundaries

### 1.1 Respect the layer hierarchy

The codebase follows a strict layered architecture. Dependencies flow **downward only**:

```
api/dto.rs          -- Candid-facing input/output types
    |
lib.rs              -- Canister endpoints (thin wrappers) + *_internal business logic
    |
service/guards.rs   -- Authorization guards
    |
domain/*            -- Pure domain types and logic (no store access)
    |
state/store.rs      -- Stable memory persistence
```

- **Canister endpoints** (`#[ic_cdk::update]`, `#[ic_cdk::query]`) must be thin wrappers that extract `ic_cdk::api::msg_caller()` and `ic_cdk::api::time()`, then delegate to an `*_internal` function.
- **`*_internal` functions** contain business logic and are unit-testable without the IC runtime.
- **Domain types** (`domain/*`) must never import from `state::store` or `service`. They are pure data structures and validation logic.
- **Guards** (`service/guards.rs`) handle authorization checks and return `ApiResult<T>`.

### 1.2 Keep canister endpoints thin

Every canister endpoint follows this pattern:

```rust
#[ic_cdk::update]
fn do_something(input: DoSomethingInput) -> ApiResult<DoSomethingResponse> {
    do_something_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}
```

Never put business logic directly in the `#[ic_cdk::*]` function. The only exception is when you need `await` for `raw_rand()` or inter-canister calls before calling the internal function.

### 1.3 Async endpoints: minimize pre-await logic

When an endpoint requires an async operation (signing, `raw_rand`), perform the async call first, then pass the result into the synchronous internal function:

```rust
#[ic_cdk::update]
async fn create_agent_invite(input: CreateAgentInviteInput) -> ApiResult<CreateAgentInviteResponse> {
    let caller = ic_cdk::api::msg_caller();
    let timestamp_ns = ic_cdk::api::time();
    let random_seed = ic_cdk::management_canister::raw_rand().await.map_err(|e| ...)?;
    create_agent_invite_internal(caller, timestamp_ns, is_controller, input, random_seed)
}
```

This keeps the internal function synchronous and testable.

---

## 2. Error Handling

### 2.1 Use `ApiResult<T>` for all endpoint returns

All public-facing functions return `ApiResult<T>` (alias for `Result<T, ApiError>`). Never use `panic!`, `unwrap()`, or `expect()` in business logic paths.

### 2.2 Use `ReasonCode` constants for error codes

Error reason codes must be defined as `&'static str` constants on the `ReasonCode` struct in `domain/audit.rs`. Never use inline string literals for reason codes in guards or business logic:

```rust
// Good
Err(ApiError::new(ReasonCode::WALLET_NOT_FOUND, format!("wallet {id} not found")))

// Bad
Err(ApiError::new("wallet_not_found", "wallet not found"))
```

For dynamic reason codes (e.g., policy-related), use the `ReasonCode::` builder methods:

```rust
ReasonCode::policy_rule_deny(rule_id)    // -> "policy_rule_deny::{rule_id}"
ReasonCode::invalid_transition(&from, &to) // -> "invalid_transition::{from}_{to}"
```

### 2.3 Reason code naming convention

Reason codes use `snake_case` with `::` as a namespace separator:

```
{category}_{action}             -- e.g., "wallet_not_found"
{category}_{action}::{detail}   -- e.g., "policy_rule_deny::rule_42"
```

### 2.4 Error messages should include context

Error messages should be human-readable and include the relevant ID or value:

```rust
// Good
format!("wallet {wallet_id} not found")
format!("wallet agent {caller} is not active")

// Bad
"not found"
"unauthorized"
```

---

## 3. Authorization & Guards

### 3.1 Always authorize before mutating

Every `*_internal` function that modifies state must call an `ensure_*` guard from `service/guards.rs` before any state mutation. The standard guards are:

| Guard | Use when |
|-------|----------|
| `ensure_controller` | Controller-only operations |
| `ensure_wallet_owner` | Wallet owner operations |
| `ensure_wallet_owner_or_active_bound_agent` | Read operations on wallet resources |
| `ensure_active_wallet_submitter` | Agent submitting requests (owner or bound active agent) |
| `ensure_policy_owner` | Policy owner operations |
| `ensure_policy_owner_or_delegated_agent` | Policy creation by owner or delegated agent |
| `ensure_active_agent_with_audit` | Agent status check with automatic audit trail on failure |

### 3.2 Reject anonymous principals

Always reject `Principal::anonymous()` for any authenticated operation. Guards already do this, but if you write a new authorization path, check explicitly:

```rust
if caller == Principal::anonymous() {
    return Err(ApiError::new(
        ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED,
        "caller cannot be anonymous",
    ));
}
```

### 3.3 Controller check pattern

Use `is_caller_controller()` from `lib.rs` and pass the boolean to internal functions rather than re-checking inside:

```rust
#[ic_cdk::update]
fn my_endpoint(input: MyInput) -> ApiResult<MyResponse> {
    my_endpoint_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        input,
    )
}
```

---

## 4. State Management

### 4.1 All persistence goes through `state::store`

Never access `thread_local!` storage directly from `lib.rs` or `service/`. Always go through `store::` functions. The store module owns all stable memory maps and counters.

### 4.2 ID generation uses sequential counters

IDs are generated via `store::next_*_id()` and formatted with zero-padded 20-digit sequences using the helpers in `state/ids.rs`:

```
req-00000000000000000001
agt-00000000000000000001
inv-00000000000000000001
wlt-00000000000000000001
usr-00000000000000000001
```

This format ensures lexicographic ordering matches insertion order. Never construct IDs manually outside `state/ids.rs`.

### 4.3 Storable types use Candid encoding

All types stored in stable memory implement `Storable` using Candid `encode_one`/`decode_one`. When adding a new stored type, follow the existing pattern and use `Bound::Unbounded`.

### 4.4 Schema versioning

Schema migrations live in `store::ensure_schema_version()`. When adding a migration:
1. Add a new match arm in `migrate_schema()` for the next version number.
2. Migrations must be **idempotent** -- safe to re-run if a trap occurs mid-migration.
3. Bump `CURRENT_SCHEMA_VERSION`.

### 4.5 Minimize multi-step state mutations

ICP canisters can trap mid-execution, leaving state partially updated. When a function must update multiple maps:
- Order writes so that the most critical one (the primary record) happens last.
- Consider what happens if a trap occurs between writes.
- Document the failure mode in a comment if perfect atomicity isn't achievable.

---

## 5. Domain Types

### 5.1 All Candid-facing types derive the standard set

```rust
#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
```

Add `PartialOrd, Ord` only when the type is used as a map key or requires ordering.

### 5.2 Use `#[serde(default)]` for fields added after initial deployment

When extending a stored struct with a new field, mark it `#[serde(default)]` so that records written before the field existed can still deserialize:

```rust
#[serde(default)]
pub new_field: Option<String>,
```

### 5.3 Status transitions must go through `transition_to()`

Never set `.status` directly on domain records. Always use the `transition_to()` method which validates the transition against the allowed state machine:

```rust
request.transition_to(RequestStatus::Approved, timestamp_ns)?;
```

The valid transitions are defined in `is_valid_transition()` / `is_valid_agent_transition()` / `is_valid_invite_transition()` functions using exhaustive `matches!()` macros.

### 5.4 Timestamp fields use nanoseconds

All timestamp fields are `u64` in nanoseconds (IC time format). Name them with `_ns` suffix:

```rust
pub created_at_ns: u64,
pub updated_at_ns: u64,
pub expires_at_ns: u64,
```

---

## 6. API DTOs

### 6.1 Separate Input/Response types for each endpoint

Each endpoint gets its own `*Input` and `*Response` struct in `api/dto.rs`. Never reuse an input type across endpoints even if the fields look similar -- they may diverge.

### 6.2 List responses include `total` count

All list/paginated responses follow this shape:

```rust
pub struct ListFoosResponse {
    pub items: Vec<Foo>,
    pub total: u64,
}
```

### 6.3 Pagination uses `PaginationInput`

All list endpoints accept `Option<PaginationInput>` and resolve it through `resolve_pagination()`:

```rust
let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);
```

---

## 7. Input Validation

### 7.1 Validate all string inputs at the API boundary

Use `validate_field_size()` from `service/guards.rs` to enforce byte-length limits on every user-provided string field **before** any business logic:

```rust
validate_field_size("explanation", &input.explanation, config.max_explanation_bytes as usize)?;
validate_field_size("dedup_key", dedup_key, config.max_dedup_key_bytes as usize)?;
```

For X402-specific fields, use `validate_x402_field_size()` which produces X402-namespaced reason codes.

### 7.2 Size limits are configured in `RuntimeConfig`

All maximum byte sizes come from `RuntimeConfig` with defaults defined as `DEFAULT_MAX_*` constants in `config.rs`. Never hardcode size limits inline.

### 7.3 Validate early, fail fast

Perform all validation (field sizes, format checks, authorization) before any state mutation. The typical flow is:

```
1. Authorization guard
2. Input validation (sizes, formats)
3. Load existing state
4. Business logic checks (status, dedup, rate limits)
5. State mutation
6. Audit trail
```

---

## 8. Audit Trail

### 8.1 Emit audit events for all state transitions

Every status transition, authorization rejection, or significant event must produce an `AuditEvent` via `store::append_audit_event()`:

```rust
store::append_audit_event(AuditEvent {
    request_id: request_id.to_string(),
    event_type: AuditEventType::StatusTransition,
    from_status: Some(old_status),
    to_status: Some(new_status),
    reason_code: ReasonCode::APPROVAL_APPROVED.to_string(),
    actor: caller,
    timestamp_ns,
});
```

### 8.2 Audit event types

Use the appropriate `AuditEventType` variant:
- `RequestCreated` -- new request submitted
- `StatusTransition` -- successful status change
- `TransitionRejected` -- attempted invalid transition
- `AuthorizationRejected` -- caller not authorized
- `ExecutionMetadataUpdated` -- tx hash or finality recorded
- `SpendHoldReserved` / `SpendHoldReleased` -- spend tracking
- `ReplayRejected` -- duplicate submission blocked

### 8.3 Always audit before returning errors on security-relevant paths

When rejecting an unauthorized action, log the audit event **before** returning the error:

```rust
store::append_audit_event(AuditEvent { ... });  // Audit first
Err(ApiError::new(ReasonCode::UNAUTHORIZED_APPROVER, "..."))  // Then error
```

---

## 9. Testing

### 9.1 Unit tests go in `#[cfg(test)] mod tests` within each file

Each module has its own `tests` submodule. Use `store::reset_for_tests(vec![])` to initialize clean state for each test.

### 9.2 Test helper: `principal(seed: u8)`

Create deterministic test principals using:

```rust
fn principal(seed: u8) -> Principal {
    Principal::self_authenticating([seed; 32])
}
```

### 9.3 Test all valid transitions and at least one invalid

For any state machine, test every allowed transition and verify at least one invalid transition produces the correct error.

### 9.4 Test names describe expected behavior

Use descriptive test names in `snake_case`:

```rust
#[test]
fn ensure_wallet_owner_rejects_non_owner() { ... }

#[test]
fn valid_transitions_succeed() { ... }

#[test]
fn invite_secret_hash_and_verify_are_consistent() { ... }
```

### 9.5 Internal functions are the primary test surface

Test `*_internal` functions directly. The thin canister endpoint wrappers don't need their own unit tests -- they are covered by PocketIC integration tests.

### 9.6 Use PocketIC for integration tests

End-to-end flows that involve multiple canister calls, async operations, or inter-canister communication are tested via PocketIC in the `tests/` directory.

---

## 10. Rate Limiting & Replay Protection

### 10.1 Dedup keys prevent duplicate submissions

When an endpoint accepts an optional `dedup_key`, check it before creating the request:

```rust
if let Some(ref key) = input.dedup_key {
    if let Some(existing) = store::find_request_by_dedup_key(key, config.dedup_retention_ns, timestamp_ns) {
        return Err(ApiError::new(ReasonCode::DUPLICATE_DEDUP_KEY, ...));
    }
}
```

### 10.2 Rate limits use per-minute sliding windows

Rate limiting is enforced per agent using `store::enforce_wallet_rate_limit()` with configurable `max_requests_per_minute_per_agent` and `max_active_requests_per_agent` from `RuntimeConfig`.

### 10.3 Replay protection for callbacks

TX hash and payment result callbacks must check for replay before accepting:

```rust
if let Err(conflicting_id) = store::record_tx_hash_submission(&tx_hash, &request_id, ...) {
    // Replay detected -- audit and return error
}
```

---

## 11. EVM & Cryptographic Operations

### 11.1 Amounts are strings at the API boundary, `u128` internally

EVM amounts come in as `String` in `EvmIntent` and are parsed to `u128` for policy evaluation and spend holds. This accommodates Candid's limited numeric types.

### 11.2 EVM addresses must be lowercase hex

All EVM addresses (`to`, `pay_to`, `asset`) are normalized to lowercase `0x`-prefixed 40-char hex before storage and comparison.

### 11.3 Chain IDs use `eip155:{chain_id}` format

Chain references follow the CAIP-2 format: `eip155:8453` (Base Mainnet), `eip155:84532` (Base Sepolia). Use `RequestIntent::chain_ref()` to generate.

### 11.4 Signing uses the management canister or test canister

The `SigningBackend` config determines whether ECDSA signing goes through:
- `ManagementCanister` -- production, uses `sign_with_ecdsa`
- `ChainKeyTestingCanister` -- testing, uses a dedicated test canister

In test code, `#[cfg(test)]` blocks provide mock signing that doesn't require async calls.

---

## 12. Policy System

### 12.1 Policies are versioned

Policy changes go through a versioned workflow:
1. `create_policy` -- creates version 1 (Active or PendingApproval)
2. `submit_policy_change` -- creates a `PolicyChangeRequest` against a `base_version`
3. `approve_policy_change` -- applies the change, creating a new version

Always check `base_version == active_version` before applying changes to prevent stale overwrites.

### 12.2 Policy bindings link wallets to policies

`WalletPolicyBinding` maps a wallet to one or more policy IDs. All referenced policies must:
- Exist
- Be Active
- Match the wallet's chain type
- Be owned by the wallet owner

### 12.3 Policy evaluation returns a decision with explanation

`evaluate_policy_specs()` returns both a `PolicyDecision` (AutoApprove/Escalate/Deny) and a `PolicyExplain` with matched rules and reason codes. Both must be stored on the request for auditability.

---

## 13. X402 Payment Flow

### 13.1 X402 requests follow a multi-step lifecycle

```
Created -> Approved -> SignedPaymentPayload -> SubmittedWithPaymentHeader -> PaidAndDelivered
                                                                         -> PaymentFailed
```

### 13.2 Facilitator trust is configured, not hardcoded

Trusted facilitator URLs and their capabilities (scheme + network) are configured via `RuntimeConfig.facilitator_capabilities`. Always validate facilitator URLs against this config using `facilitator_urls_match()`.

### 13.3 Validate X402 payment-required headers

Parse and validate the `402 Payment Required` header using `parse_payment_required()` before creating an X402 request. Validate version, scheme, network, and amounts.

---

## 14. Configuration

### 14.1 All tunable values live in `RuntimeConfig`

Never hardcode operational parameters. Add them to `RuntimeConfig` with a `DEFAULT_*` constant and an `Option<T>` field in `RuntimeConfigInput`.

### 14.2 Config is validated on load

`RuntimeConfig::validate()` runs after construction from input. When adding new config fields, add corresponding validation rules.

### 14.3 Config changes happen at upgrade time

Config is set during `init()` and can be updated during `post_upgrade()`. There is no runtime config update endpoint -- this is intentional for security.

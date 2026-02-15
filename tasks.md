# Security and Hardening Tasks

Date: 2026-02-15
Status: Active

## Decisions Locked

1. Read/query APIs remain public for now.
2. x402 network allowlist must be environment-configurable.
3. Callback trust remains `caller == request.agent_principal` for now.

## P0 (Immediate)

- [x] Prevent async stale-write races in signing/header flows (`get_signed_payload`, `build_x402_payment_header`).
  - Scope:
    - Keep a two-phase pattern: async signing computes output first, then a final guarded persist re-reads latest request state.
    - Persist only if latest state is still `RequestStatus::Approved`.
    - Return existing artifacts for idempotent retries (`Processing` / `SignedPaymentPayload`).
  - Code snippet:
    ```rust
    let signature_hex = sign_message_hash_for_agent(caller, &message_hash).await?;
    let signed_payload = SignedPayload {
        canonical_payload,
        signature_hex,
    };
    let (status, signed_payload) = persist_signed_payload_if_still_approved(
        &request_id,
        caller,
        timestamp_ns,
        signed_payload,
    )?;
    ```
    ```rust
    if latest_request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&latest_request.status, &RequestStatus::Processing),
            "request is no longer ready for signing",
        ));
    }
    ```
    ```rust
    if latest_request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &latest_request.status,
                &RequestStatus::SignedPaymentPayload,
            ),
            "request is no longer ready for x402 header building",
        ));
    }
    ```

- [x] Add regression tests proving terminalized requests cannot be resurrected by stale async writes.
  - Test expectations:
    - Start from `Approved`.
    - Move request to terminal state (for example `Cancelled`) before stale persist call.
    - Assert stale persist fails with `invalid_transition`.
    - Assert no payload/header is written and terminal state remains unchanged.
  - Code snippet:
    ```rust
    let result = persist_signed_payload_if_still_approved(
        request_id,
        agent,
        3,
        SignedPayload {
            canonical_payload: "payload".to_string(),
            signature_hex: "0xabc".to_string(),
        },
    );
    let error = result.expect_err("stale write must fail");
    assert_eq!(
        error.reason_code,
        ReasonCode::invalid_transition(&RequestStatus::Cancelled, &RequestStatus::Processing)
    );
    ```
    ```rust
    let result = persist_x402_header_if_still_approved(
        request_id,
        agent,
        3,
        "nonce-1",
        "PAYMENT-SIGNATURE: x402v2:abc".to_string(),
    );
    let error = result.expect_err("stale header write must fail");
    assert_eq!(
        error.reason_code,
        ReasonCode::invalid_transition(
            &RequestStatus::Cancelled,
            &RequestStatus::SignedPaymentPayload,
        )
    );
    ```

- [x] Reject `Principal::anonymous()` in security-sensitive identity roles (approvers at init, direct agent creation, invite claim caller, optional invite expected principal).
  - Scope:
    - `initialize_runtime`: reject anonymous approvers.
    - `create_agent_internal`: reject anonymous agent principal.
    - `claim_agent_invite_internal`: reject anonymous caller.
    - `create_agent_invite_internal`: reject anonymous `expected_principal` when provided.
  - Code snippet:
    ```rust
    fn ensure_non_anonymous_principal(principal: Principal, field: &str) -> ApiResult<()> {
        if principal != Principal::anonymous() {
            return Ok(());
        }
        Err(ApiError::new(
            ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED,
            format!("{field} cannot be anonymous principal"),
        ))
    }
    ```
    ```rust
    for approver in &args.approvers {
        if *approver == Principal::anonymous() {
            return Err("approvers cannot include anonymous principal".to_string());
        }
    }
    ```

- [x] Centralize runtime/environment config in one object and persist it (x402 allowed networks, ECDSA key candidates, x402 field limits, dedup/replay windows, read API visibility flag).
  - Scope:
    - Define config shape in one place (`RuntimeConfig` + `RuntimeConfigInput`).
    - Parse/validate once during init.
    - Persist in stable memory and read through one accessor in request paths.
  - Code snippet:
    ```rust
    #[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct RuntimeConfig {
        pub allowed_x402_networks: Vec<String>,
        pub ecdsa_key_name_candidates: Vec<String>,
        pub max_x402_payment_required_header_bytes: u32,
        pub max_x402_payment_header_bytes: u32,
        pub max_x402_payment_response_bytes: u32,
        pub max_x402_failure_detail_bytes: u32,
        pub max_x402_nonce_bytes: u32,
        pub dedup_retention_ns: u64,
        pub replay_retention_ns: u64,
        pub read_apis_public: bool,
    }
    ```
    ```rust
    let runtime_config = RuntimeConfig::from_input(args.config)?;
    store::set_runtime_config(runtime_config);
    ```
    ```rust
    pub fn runtime_config() -> RuntimeConfig {
        RUNTIME_CONFIG.with(|config| config.borrow().get().clone())
    }
    ```

- [x] Enforce x402 network allowlist from centralized runtime config (never from request-provided header content).
  - Scope:
    - Parse `PAYMENT-REQUIRED`, but route selection must be intersected with configured allowlist.
    - Fail closed with `x402_unsupported_network` when request routes are outside configured networks.
    - Cover with e2e config override test.
  - Code snippet:
    ```rust
    let runtime_config = store::runtime_config();
    let requirement = parse_payment_required(&payment_required_header)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let selected_route = select_exact_route(&requirement, &runtime_config.allowed_x402_networks)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    ```
    ```rust
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        allowed_x402_networks: Some(vec!["eip155:1".to_string()]),
        ..RuntimeConfigInput::default()
    }));
    ```

## P1 (Next)

- [x] Implement full `FieldSource::X402` policy evaluation for:
  - `resource_origin`
  - `network`
  - `asset`
  - `pay_to`
  - amount caps
  - Scope:
    - Extend policy evaluation context to include both tx and optional x402 fields.
    - Implement `FieldSource::X402` resolution in `read_field_value`.
    - Evaluate x402 rules in `submit_x402_payment_request_internal` using persisted `X402PaymentContext`.
    - Fail closed when a policy references `FieldSource::X402` but x402 context is absent.
    - Add unit tests for `Eq`/`In`/`NotIn` and `Lte`/`Gte` over x402 fields with deterministic reason fragments.
  - Code snippet:
    ```rust
    pub struct PolicyEvalContext<'a> {
        pub tx: &'a TxContext,
        pub x402: Option<&'a X402PaymentContext>,
    }

    fn read_field_value(cond: &PolicyCondition, ctx: &PolicyEvalContext<'_>) -> Option<FieldValue> {
        match cond.field_source {
            FieldSource::Tx => read_tx_field(cond.field.as_str(), ctx.tx),
            FieldSource::X402 => read_x402_field(cond.field.as_str(), ctx.x402),
            _ => None,
        }
    }
    ```
    ```rust
    let eval_ctx = PolicyEvalContext {
        tx: &tx_ctx,
        x402: request.x402_payment.as_ref(),
    };
    let policy_explain = evaluate_policy_specs(&intent.method, &specs, &eval_ctx);
    ```

- [x] Add size limits for all user-controlled string fields.
  - Scope:
    - Add runtime-configurable limits for non-x402 user inputs (`explanation`, `dedup_key`, agent labels/metadata, invite label override, callback failure reason, IDs that can be client-provided).
    - Centralize checks in one helper and call it at every input boundary.
    - Keep x402-specific limits on their current dedicated limits.
    - Add boundary tests for exact limit, over limit, and UTF-8 byte-length behavior.
  - Code snippet:
    ```rust
    pub(crate) fn validate_field_size(field: &str, value: &str, max_bytes: usize) -> ApiResult<()> {
        if value.len() <= max_bytes {
            return Ok(());
        }
        Err(ApiError::new(
            format!("input_field_too_large::{field}"),
            format!("{field} exceeds max size: {} bytes > {max_bytes} bytes", value.len()),
        ))
    }
    ```
    ```rust
    validate_field_size(
        "explanation",
        &input.explanation,
        runtime_config.max_explanation_bytes as usize,
    )?;
    if let Some(dedup_key) = input.dedup_key.as_ref() {
        validate_field_size(
            "dedup_key",
            dedup_key,
            runtime_config.max_dedup_key_bytes as usize,
        )?;
    }
    ```

- [x] Add pagination for audit events in `get_request` response.
  - Scope:
    - Add paginated audit read path while preserving current request retrieval behavior.
    - Return both paged `audit_events` and `audit_events_total`.
    - Use existing `PaginationInput` semantics (`offset`, `limit`) and default window.
    - Add tests for deterministic ordering, offset/limit bounds, and total count.
  - Code snippet:
    ```rust
    #[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct GetRequestResponse {
        pub request: AgentWalletRequest,
        pub audit_events: Vec<AuditEvent>,
        pub audit_events_total: u64,
    }
    ```
    ```rust
    let (audit_events, audit_events_total) =
        store::get_audit_events_paginated(&request_id, pagination.as_ref());
    Ok(GetRequestResponse {
        request,
        audit_events,
        audit_events_total,
    })
    ```

- [x] Add per-agent rate/usage controls to reduce cycles/storage abuse.
  - Scope:
    - Add runtime-configurable per-agent request rate and active-request ceilings.
    - Enforce checks before expensive operations (policy evaluation, signing, x402 parsing/signing).
    - Persist counters/windows in stable memory to survive upgrades.
    - Emit audit events for throttled/rejected actions with deterministic reason codes.
    - Add unit tests and e2e tests covering burst behavior and window reset.
  - Code snippet:
    ```rust
    let runtime_config = store::runtime_config();
    store::enforce_agent_rate_limit(
        caller,
        timestamp_ns,
        runtime_config.max_requests_per_minute_per_agent,
        runtime_config.max_active_requests_per_agent,
    )?;
    ```
    ```rust
    if active_requests_for_agent > max_active_requests {
        return Err(ApiError::new(
            "agent_usage_limit_exceeded::active_requests",
            "agent has too many active requests",
        ));
    }
    ```

- [x] Replace caller-asserted facilitator capabilities with trusted verification source.
  - Scope:
    - Remove trust in `input.supported_capabilities` for authorization decisions.
    - Load facilitator capabilities from a trusted source (runtime config / controller-managed registry / attested source).
    - Validate route support against trusted capabilities plus pinned facilitator URL.
    - Add tests proving caller-supplied spoofed capabilities cannot bypass checks.
  - Code snippet:
    ```rust
    let trusted_capabilities = store::runtime_config()
        .facilitator_capabilities
        .iter()
        .find(|entry| facilitator_urls_match(&entry.url, &input.facilitator_url))
        .map(|entry| entry.capabilities.clone())
        .ok_or_else(|| {
            ApiError::new(
                ReasonCode::X402_UNPINNED_FACILITATOR,
                "facilitator is not in trusted capability registry",
            )
        })?;

    validate_facilitator_support(
        &input.facilitator_url,
        &pinned_facilitators,
        &trusted_capabilities,
        &selected_route,
    )
    .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    ```

## P2 (Maintainability and Reliability)

- [x] Add explicit stable-memory schema versioning and migration tests.
  - Scope:
    - Add an explicit schema version `StableCell` in `src/state/store.rs` (new memory id) and migrate on startup/upgrade.
    - Introduce a deterministic migration runner (`vN -> vN+1`) with trap-on-unknown-version behavior.
    - Add tests that seed prior schema version and assert migration produces readable state for requests/policies/config.
    - Document schema-version bump rules in `docs/learnings.md` whenever a stable layout changes.
  - Code snippet:
    ```rust
    const MEMORY_ID_SCHEMA_VERSION: MemoryId = MemoryId::new(37);
    const CURRENT_SCHEMA_VERSION: u32 = 3;

    thread_local! {
        static SCHEMA_VERSION: RefCell<StableCell<u32, Memory>> = RefCell::new(
            StableCell::init(memory(MEMORY_ID_SCHEMA_VERSION), CURRENT_SCHEMA_VERSION)
        );
    }

    pub fn ensure_schema_version() -> Result<(), String> {
        SCHEMA_VERSION.with(|cell| {
            let mut cell = cell.borrow_mut();
            let mut version = *cell.get();
            while version < CURRENT_SCHEMA_VERSION {
                version = migrate_schema(version)?;
            }
            cell.set(version);
            Ok(())
        })
    }
    ```

- [x] Add decode-failure and rollback-aware upgrade tests.
  - Scope:
    - Extend PocketIC upgrade coverage with a negative-path test where upgrade decode fails.
    - Assert failed upgrade does not corrupt committed pre-upgrade state (requests, policy binding, spend windows).
    - Add rollback-aware test: fail upgrade with incompatible wasm, then upgrade with good wasm, and re-assert state integrity.
    - Keep retry logic deterministic (bounded retries + explicit error assertions).
  - Code snippet:
    ```rust
    let failed = pic.upgrade_canister(canister_id, incompatible_wasm, vec![], Some(controller));
    assert!(failed.is_err(), "incompatible upgrade should fail");

    let request_after_failure: ApiResult<GetRequestResponse> = query_call(
        &pic,
        agent,
        canister_id,
        "get_request",
        encode_args((request_id.clone(), Option::<PaginationInput>::None)).unwrap(),
    );
    assert!(request_after_failure.is_ok(), "state must remain readable after failed upgrade");

    pic.upgrade_canister(canister_id, wasm_module().clone(), vec![], Some(controller))
        .expect("rollback to known-good wasm should succeed");
    ```

- [x] Refactor duplicated request creation logic (standard + x402 paths).
  - Scope:
    - Extract shared flow from `submit_agent_wallet_request_internal` and `submit_x402_payment_request_internal`.
    - Centralize dedup, rate-limit, agent-policy loading, request insert, audit append, and final status transition.
    - Keep call sites responsible only for input-specific parsing/context assembly (`intent`, optional `x402_context`).
    - Add focused tests to prove parity with current reason codes and statuses.
  - Code snippet:
    ```rust
    struct RequestCreationInput {
        caller: Principal,
        timestamp_ns: u64,
        intent: RequestIntent,
        explanation: String,
        dedup_key: Option<String>,
        x402_payment: Option<X402PaymentContext>,
    }

    fn create_request_with_policy(input: RequestCreationInput) -> ApiResult<SubmitAgentWalletRequestResponse> {
        // shared dedup/rate-limit/policy-eval/insert/transition path
    }
    ```

- [x] Refactor shared auth/audit checks across sign/callback/x402 handlers.
  - Scope:
    - Extract helper for caller ownership checks + standardized `AuthorizationRejected` audit event write.
    - Reuse helper in `get_signed_payload_internal`, `submit_tx_hash_callback_internal`, `submit_tx_finality_callback_internal`, `build_x402_payment_header_internal`, and `submit_x402_payment_result_internal`.
    - Keep reason codes stable (`unauthorized_signer`, `unauthorized_callback_caller`) and preserve existing messages.
    - Add regression tests validating identical audit payload after refactor.
  - Code snippet:
    ```rust
    fn ensure_request_actor_with_audit(
        caller: Principal,
        request: &AgentWalletRequest,
        request_id: &str,
        reason_code: &'static str,
        message: &'static str,
        timestamp_ns: u64,
    ) -> ApiResult<()> {
        if caller == request.agent_principal {
            return Ok(());
        }
        store::append_audit_event(AuditEvent {
            request_id: request_id.to_string(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: reason_code.to_string(),
            actor: caller,
            timestamp_ns,
        });
        Err(ApiError::new(reason_code, message))
    }
    ```

- [x] Extract shared pagination helper.
  - Scope:
    - Remove repeated `offset/limit` extraction in list/query functions and store helpers.
    - Add one helper to compute pagination window with consistent defaults and saturating conversions.
    - Reuse for `list_pending_approvals_internal`, `list_policies_internal`, `list_policy_change_requests_internal`, `list_policy_versions_internal`, and `get_audit_events_paginated`.
    - Add tests for default limit, overflow offset, and `limit=0` behavior.
  - Code snippet:
    ```rust
    fn pagination_window(pagination: Option<&PaginationInput>, default_limit: usize) -> (usize, usize) {
        let offset = pagination.and_then(|p| p.offset).unwrap_or_default() as usize;
        let limit = pagination.and_then(|p| p.limit).unwrap_or(default_limit as u64) as usize;
        (offset, limit)
    }

    let (offset, limit) = pagination_window(pagination.as_ref(), 50);
    let items = all_matching.iter().skip(offset).take(limit).cloned().collect::<Vec<_>>();
    ```

- [x] Consolidate policy-binding source of truth (remove dual binding ambiguity).
  - Scope:
    - Remove legacy `policy_binding: Option<String>` from `AgentRecord`/invite DTO flow or clearly mark as deprecated read-only.
    - Use `AgentPolicyBinding` map (`store::get_agent_policy_binding`) as the only authoritative source for policy resolution.
    - If migration is needed, migrate legacy single binding into `AgentPolicyBinding.policy_ids` deterministically.
    - Add migration/compatibility tests for agents created from invites that currently carry `policy_binding`.
  - Code snippet:
    ```rust
    // canonical policy lookup path
    let binding = store::get_agent_policy_binding(&agent.agent_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_binding_not_found(&agent.agent_id),
            format!("policy binding not found for agent {}", agent.agent_id),
        )
    })?;
    ```

- [x] Consolidate duplicate policy-load error mapping.
  - Scope:
    - Replace inline `LoadActivePolicyError` mapping in request submit paths with `map_policy_load_error`.
    - Keep reason-code parity (`policy_not_found`, `policy_inactive`, `policy_binding_chain_mismatch`) including `VersionMissing`.
    - Add unit tests asserting every `LoadActivePolicyError` variant maps to the expected `ApiError`.
    - Ensure new call sites (including x402 submit path) only use centralized mapper.
  - Code snippet:
    ```rust
    let loaded_specs = store::load_active_policy_specs(&binding.policy_ids, ChainType::Evm)
        .map_err(map_policy_load_error)?;

    fn map_policy_load_error(error: store::LoadActivePolicyError) -> ApiError {
        match error {
            store::LoadActivePolicyError::NotFound(policy_id) => ApiError::new(
                ReasonCode::policy_not_found(&policy_id),
                format!("policy {policy_id} not found"),
            ),
            store::LoadActivePolicyError::Inactive(policy_id) => ApiError::new(
                ReasonCode::policy_inactive(&policy_id),
                format!("policy {policy_id} is inactive"),
            ),
            store::LoadActivePolicyError::ChainMismatch(policy_id) => ApiError::new(
                ReasonCode::policy_binding_chain_mismatch(&policy_id),
                format!("policy {policy_id} chain mismatch"),
            ),
            store::LoadActivePolicyError::VersionMissing(policy_id) => ApiError::new(
                ReasonCode::policy_not_found(&policy_id),
                format!("policy {policy_id} active version missing"),
            ),
        }
    }
    ```

## Backlog Enhancements

1. Complete remaining P1 scenarios in `docs/design/e2e-test-plan.md`.
2. Add true HTTP-boundary x402 end-to-end tests.
3. Add metrics and alerting for auth failures, replay rejects, storage growth, cycles burn.

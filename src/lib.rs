use candid::Principal;

use crate::api::dto::{
    AgentStatus, ApiError, ApiResult, BuildX402PaymentHeaderInput, BuildX402PaymentHeaderResponse,
    ClaimAgentInviteInput, ClaimAgentInviteResponse, ControllerCancelRequestInput,
    CreateAgentInput, CreateAgentInviteInput, CreateAgentInviteResponse, CreateAgentResponse,
    CreatePolicyInput, CreatePolicyResponse, GetAgentResponse, GetInviteResponse,
    GetRequestResponse, InitArgs, ListAgentsResponse, ListInvitesResponse,
    ListPendingApprovalsResponse, ListPoliciesResponse, ListPolicyChangeRequestsResponse,
    ListPolicyVersionsResponse, PaginationInput, PendingApprovalItem, SetAgentPolicyBindingInput,
    SimulatePolicyDecisionInput, SubmitAgentWalletRequestInput, SubmitAgentWalletRequestResponse,
    SubmitPolicyChangeInput, SubmitPolicyChangeResponse, SubmitTxFinalityCallbackInput,
    SubmitTxHashCallbackInput, SubmitX402PaymentRequestInput, SubmitX402PaymentResultInput,
    UpdatePolicyLifecycleInput, X402PaymentFailureSource, X402PaymentResult,
};
use crate::domain::agent::{
    build_invite_secret, hash_invite_secret, verify_invite_secret, AgentInvite, AgentRecord,
    InviteStatus,
};
use crate::domain::approval::ApprovalDecision;
use crate::domain::audit::{AuditEvent, AuditEventType, ReasonCode};
use crate::domain::execution::{
    build_signed_payload_canonical_payload, extract_tx_context, hash_message_sha256, hex_encode,
    is_valid_tx_hash, validate_preflight, GetSignedPayloadResponse, SignedPayload,
    TxFinalityStatus,
};
use crate::domain::policy::{
    evaluate_policy_specs, AgentPolicyBinding, ChainType, PolicyChangeRequestRecord,
    PolicyChangeStatus, PolicyDecision, PolicyExplain, PolicyHead, PolicyLifecycleStatus,
    PolicyVersionRecord, SpendWindowAggregate,
};
use crate::domain::request::{
    AgentWalletRequest, EvmIntent, RequestIntent, RequestStatus, X402PaymentContext,
    X402RetryArtifacts,
};
use crate::domain::x402::{
    build_payment_canonical_payload, build_payment_header, parse_payment_required,
    select_exact_route, validate_facilitator_support, X402AcceptedRoute, X402Capability,
};
use crate::service::guards::{
    ensure_active_agent, ensure_active_agent_with_audit, ensure_controller, ensure_policy_owner,
    facilitator_urls_match, validate_x402_field_size,
};
use crate::state::store;

pub mod api;
pub mod domain;
pub mod service;
pub mod state;

#[cfg(not(test))]
const ECDSA_KEY_NAME_CANDIDATES: [&str; 3] = ["key_1", "test_key_1", "dfx_test_key"];

const MAX_X402_PAYMENT_REQUIRED_HEADER_BYTES: usize = 16 * 1024;
const MAX_X402_PAYMENT_HEADER_BYTES: usize = 2 * 1024;
const MAX_X402_PAYMENT_RESPONSE_BYTES: usize = 16 * 1024;
const MAX_X402_FAILURE_DETAIL_BYTES: usize = 2 * 1024;
const MAX_X402_NONCE_BYTES: usize = 512;

#[ic_cdk::init]
fn init(args: InitArgs) {
    store::set_approvers(args.approvers);
}

#[ic_cdk::update]
fn submit_agent_wallet_request(
    input: SubmitAgentWalletRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    submit_agent_wallet_request_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn submit_request_approval(
    request_id: String,
    decision: ApprovalDecision,
) -> ApiResult<RequestStatus> {
    submit_request_approval_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        request_id,
        decision,
    )
}

#[ic_cdk::update]
async fn get_signed_payload(request_id: String) -> ApiResult<GetSignedPayloadResponse> {
    get_signed_payload_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), request_id).await
}

#[ic_cdk::update]
fn submit_tx_hash_callback(input: SubmitTxHashCallbackInput) -> ApiResult<RequestStatus> {
    submit_tx_hash_callback_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn submit_tx_finality_callback(input: SubmitTxFinalityCallbackInput) -> ApiResult<RequestStatus> {
    submit_tx_finality_callback_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn submit_x402_payment_request(
    input: SubmitX402PaymentRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    submit_x402_payment_request_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
async fn build_x402_payment_header(
    input: BuildX402PaymentHeaderInput,
) -> ApiResult<BuildX402PaymentHeaderResponse> {
    build_x402_payment_header_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input).await
}

#[ic_cdk::update]
fn submit_x402_payment_result(input: SubmitX402PaymentResultInput) -> ApiResult<RequestStatus> {
    submit_x402_payment_result_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn create_agent(input: CreateAgentInput) -> ApiResult<CreateAgentResponse> {
    create_agent_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        input,
    )
}

#[ic_cdk::update]
async fn create_agent_invite(
    input: CreateAgentInviteInput,
) -> ApiResult<CreateAgentInviteResponse> {
    let caller = ic_cdk::api::msg_caller();
    let timestamp_ns = ic_cdk::api::time();

    if !is_caller_controller(caller) {
        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_CONTROLLER,
            "caller is not a canister controller",
        ));
    }

    let random_seed = ic_cdk::management_canister::raw_rand()
        .await
        .map_err(|error| {
            ApiError::new(
                ReasonCode::INVITE_SECRET_GENERATION_FAILED,
                format!("failed to generate invite secret: {error:?}"),
            )
        })?;

    create_agent_invite_internal(caller, timestamp_ns, true, input, random_seed)
}

#[ic_cdk::update]
fn claim_agent_invite(input: ClaimAgentInviteInput) -> ApiResult<ClaimAgentInviteResponse> {
    claim_agent_invite_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn revoke_agent_invite(invite_id: String) -> ApiResult<InviteStatus> {
    revoke_agent_invite_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        invite_id,
    )
}

#[ic_cdk::update]
fn suspend_agent(agent_id: String) -> ApiResult<AgentStatus> {
    update_agent_status_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        agent_id,
        AgentStatus::Suspended,
    )
}

#[ic_cdk::update]
fn activate_agent(agent_id: String) -> ApiResult<AgentStatus> {
    update_agent_status_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        agent_id,
        AgentStatus::Active,
    )
}

#[ic_cdk::update]
fn revoke_agent(agent_id: String) -> ApiResult<AgentStatus> {
    update_agent_status_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        agent_id,
        AgentStatus::Revoked,
    )
}

#[ic_cdk::update]
fn controller_cancel_request(input: ControllerCancelRequestInput) -> ApiResult<RequestStatus> {
    controller_cancel_request_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        input,
    )
}

#[ic_cdk::update]
fn create_policy(input: CreatePolicyInput) -> ApiResult<CreatePolicyResponse> {
    create_policy_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        input,
    )
}

#[ic_cdk::update]
fn submit_policy_change(input: SubmitPolicyChangeInput) -> ApiResult<SubmitPolicyChangeResponse> {
    submit_policy_change_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn approve_policy_change(
    change_id: String,
    decision: ApprovalDecision,
) -> ApiResult<PolicyChangeRequestRecord> {
    approve_policy_change_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        change_id,
        decision,
    )
}

#[ic_cdk::update]
fn set_agent_policy_binding(input: SetAgentPolicyBindingInput) -> ApiResult<AgentPolicyBinding> {
    set_agent_policy_binding_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        input,
    )
}

#[ic_cdk::query]
fn get_request(request_id: String) -> ApiResult<GetRequestResponse> {
    get_request_internal(request_id)
}

#[ic_cdk::query]
fn list_pending_approvals(pagination: Option<PaginationInput>) -> ListPendingApprovalsResponse {
    list_pending_approvals_internal(pagination)
}

#[ic_cdk::query]
fn get_agent_policy_binding(agent_id: String) -> ApiResult<AgentPolicyBinding> {
    get_agent_policy_binding_internal(agent_id)
}

#[ic_cdk::query]
fn get_policy(policy_id: String) -> ApiResult<PolicyHead> {
    get_policy_internal(policy_id)
}

#[ic_cdk::query]
fn get_policy_version(policy_id: String, version: Option<u64>) -> ApiResult<PolicyVersionRecord> {
    get_policy_version_internal(policy_id, version)
}

#[ic_cdk::update]
fn deactivate_policy(input: UpdatePolicyLifecycleInput) -> ApiResult<PolicyHead> {
    deactivate_policy_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn activate_policy(input: UpdatePolicyLifecycleInput) -> ApiResult<PolicyHead> {
    activate_policy_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::query]
fn list_policies(
    status: Option<PolicyLifecycleStatus>,
    pagination: Option<PaginationInput>,
) -> ListPoliciesResponse {
    list_policies_internal(status, pagination)
}

#[ic_cdk::query]
fn list_policy_change_requests(
    status: Option<PolicyChangeStatus>,
    pagination: Option<PaginationInput>,
) -> ListPolicyChangeRequestsResponse {
    list_policy_change_requests_internal(status, pagination)
}

#[ic_cdk::query]
fn list_policy_versions(
    policy_id: String,
    pagination: Option<PaginationInput>,
) -> ListPolicyVersionsResponse {
    list_policy_versions_internal(policy_id, pagination)
}

#[ic_cdk::query]
fn simulate_policy_decision(input: SimulatePolicyDecisionInput) -> ApiResult<PolicyExplain> {
    simulate_policy_decision_internal(input)
}

#[ic_cdk::query]
fn get_agent(agent_id: String) -> ApiResult<GetAgentResponse> {
    get_agent_internal(agent_id)
}

#[ic_cdk::query]
fn get_agent_by_principal(principal: Principal) -> ApiResult<GetAgentResponse> {
    get_agent_by_principal_internal(principal)
}

#[ic_cdk::query]
fn list_agents(
    status: Option<AgentStatus>,
    pagination: Option<PaginationInput>,
) -> ListAgentsResponse {
    list_agents_internal(status, pagination)
}

#[ic_cdk::query]
fn get_invite(invite_id: String) -> ApiResult<GetInviteResponse> {
    get_invite_internal(ic_cdk::api::time(), invite_id)
}

#[ic_cdk::query]
fn list_pending_invites(pagination: Option<PaginationInput>) -> ListInvitesResponse {
    list_pending_invites_internal(ic_cdk::api::time(), pagination)
}

pub(crate) fn submit_agent_wallet_request_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitAgentWalletRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    ensure_active_agent(caller)?;

    let SubmitAgentWalletRequestInput {
        intent,
        explanation,
        dedup_key,
    } = input;

    if let Some(dedup_key_value) = dedup_key.as_ref() {
        if let Some(existing_request_id) =
            store::find_request_by_dedup_key(&caller, dedup_key_value, timestamp_ns)
        {
            if let Some(existing_request) = store::get_request(&existing_request_id) {
                store::append_audit_event(AuditEvent {
                    request_id: existing_request_id.clone(),
                    event_type: AuditEventType::ReplayRejected,
                    from_status: Some(existing_request.status.clone()),
                    to_status: Some(existing_request.status),
                    reason_code: ReasonCode::DUPLICATE_DEDUP_KEY.to_string(),
                    actor: caller,
                    timestamp_ns,
                });
            }

            return Err(ApiError::new(
                ReasonCode::DUPLICATE_DEDUP_KEY,
                format!("dedup key already used by request {existing_request_id}"),
            ));
        }
    }

    let agent = store::get_agent_by_principal(&caller).ok_or_else(|| {
        ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent not found for caller {caller}"),
        )
    })?;
    let binding = store::get_agent_policy_binding(&agent.agent_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_binding_not_found(&agent.agent_id),
            format!("policy binding not found for agent {}", agent.agent_id),
        )
    })?;
    if binding.policy_ids.is_empty() {
        return Err(ApiError::new(
            "empty_policy_binding",
            "policy_ids cannot be empty",
        ));
    }

    let tx_ctx = extract_tx_context(&intent)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let loaded_specs = store::load_active_policy_specs(&binding.policy_ids, ChainType::Evm)
        .map_err(|error| match error {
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
                format!("policy {policy_id} chain type mismatch"),
            ),
            store::LoadActivePolicyError::VersionMissing(policy_id) => ApiError::new(
                ReasonCode::policy_not_found(&policy_id),
                format!("policy {policy_id} active version missing"),
            ),
        })?;

    let specs = loaded_specs
        .iter()
        .map(|(policy_id, spec)| (policy_id.clone(), spec))
        .collect::<Vec<_>>();

    let request_id = store::next_request_id();
    let policy_explain = evaluate_policy_specs(&intent.method, &specs, &tx_ctx);
    let policy_decision = policy_explain.decision.clone();

    let request = AgentWalletRequest {
        id: request_id.clone(),
        agent_principal: caller,
        intent,
        explanation,
        dedup_key: dedup_key.clone(),
        status: RequestStatus::Created,
        policy_decision: policy_decision.clone(),
        policy_explain: policy_explain.clone(),
        signed_payload: None,
        tx_hash: None,
        terminal_block_number: None,
        terminal_reason: None,
        spend_hold_released_at_ns: None,
        x402_payment: None,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };

    store::insert_request(request);
    if let Some(dedup_key_value) = dedup_key {
        store::insert_dedup_key(&caller, &dedup_key_value, &request_id, timestamp_ns);
    }
    store::append_audit_event(AuditEvent {
        request_id: request_id.clone(),
        event_type: AuditEventType::RequestCreated,
        from_status: None,
        to_status: Some(RequestStatus::Created),
        reason_code: ReasonCode::REQUEST_CREATED.to_string(),
        actor: caller,
        timestamp_ns,
    });

    let target_status = match policy_decision {
        PolicyDecision::AutoApprove => RequestStatus::Approved,
        PolicyDecision::Escalate => RequestStatus::PendingApproval,
        PolicyDecision::Deny => RequestStatus::Rejected,
    };

    let final_status = transition_request(
        &request_id,
        target_status,
        caller,
        timestamp_ns,
        policy_explain.reason_code.clone(),
    )?;

    Ok(SubmitAgentWalletRequestResponse {
        request_id,
        status: final_status,
        policy_decision,
        policy_explain,
    })
}

pub(crate) fn submit_x402_payment_request_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitX402PaymentRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    ensure_active_agent(caller)?;

    let SubmitX402PaymentRequestInput {
        resource_origin,
        payment_required_header,
        facilitator_url,
        explanation,
        dedup_key,
    } = input;

    validate_x402_field_size(
        "payment_required_header",
        &payment_required_header,
        MAX_X402_PAYMENT_REQUIRED_HEADER_BYTES,
    )?;

    if let Some(dedup_key_value) = dedup_key.as_ref() {
        if let Some(existing_request_id) =
            store::find_request_by_dedup_key(&caller, dedup_key_value, timestamp_ns)
        {
            if let Some(existing_request) = store::get_request(&existing_request_id) {
                store::append_audit_event(AuditEvent {
                    request_id: existing_request_id.clone(),
                    event_type: AuditEventType::ReplayRejected,
                    from_status: Some(existing_request.status.clone()),
                    to_status: Some(existing_request.status),
                    reason_code: ReasonCode::DUPLICATE_DEDUP_KEY.to_string(),
                    actor: caller,
                    timestamp_ns,
                });
            }

            return Err(ApiError::new(
                ReasonCode::DUPLICATE_DEDUP_KEY,
                format!("dedup key already used by request {existing_request_id}"),
            ));
        }
    }

    let requirement = parse_payment_required(&payment_required_header)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let allowed_networks = requirement
        .accepts
        .iter()
        .filter(|route| route.scheme.eq_ignore_ascii_case("exact"))
        .map(|route| route.network.clone())
        .collect::<Vec<_>>();
    let selected_route = select_exact_route(&requirement, &allowed_networks)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;

    let chain_id = parse_chain_id_from_eip155_network(&selected_route.network)?;
    let intent = RequestIntent {
        method: "eth_sendTransaction".to_string(),
        chain_id,
        evm: EvmIntent::Transfer {
            token: Some(selected_route.asset.clone()),
            to: selected_route.pay_to.clone(),
            amount: selected_route.amount.to_string(),
        },
    };

    let agent = store::get_agent_by_principal(&caller).ok_or_else(|| {
        ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent not found for caller {caller}"),
        )
    })?;
    let binding = store::get_agent_policy_binding(&agent.agent_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_binding_not_found(&agent.agent_id),
            format!("policy binding not found for agent {}", agent.agent_id),
        )
    })?;
    if binding.policy_ids.is_empty() {
        return Err(ApiError::new(
            "empty_policy_binding",
            "policy_ids cannot be empty",
        ));
    }

    let tx_ctx = extract_tx_context(&intent)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let loaded_specs = store::load_active_policy_specs(&binding.policy_ids, ChainType::Evm)
        .map_err(|error| match error {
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
                format!("policy {policy_id} chain type mismatch"),
            ),
            store::LoadActivePolicyError::VersionMissing(policy_id) => ApiError::new(
                ReasonCode::policy_not_found(&policy_id),
                format!("policy {policy_id} active version missing"),
            ),
        })?;
    let specs = loaded_specs
        .iter()
        .map(|(policy_id, spec)| (policy_id.clone(), spec))
        .collect::<Vec<_>>();
    let policy_explain = evaluate_policy_specs(&intent.method, &specs, &tx_ctx);
    let policy_decision = policy_explain.decision.clone();

    let request_id = store::next_request_id();
    let request = AgentWalletRequest {
        id: request_id.clone(),
        agent_principal: caller,
        intent,
        explanation,
        dedup_key: dedup_key.clone(),
        status: RequestStatus::Created,
        policy_decision: policy_decision.clone(),
        policy_explain: policy_explain.clone(),
        signed_payload: None,
        tx_hash: None,
        terminal_block_number: None,
        terminal_reason: None,
        spend_hold_released_at_ns: None,
        x402_payment: Some(X402PaymentContext {
            resource_origin,
            network: selected_route.network,
            asset: selected_route.asset,
            pay_to: selected_route.pay_to,
            amount: selected_route.amount,
            max_timeout_seconds: selected_route.max_timeout_seconds,
            facilitator_url,
            retry_artifacts: X402RetryArtifacts {
                payment_required_header: Some(payment_required_header),
                payment_header: None,
                payment_response: None,
            },
        }),
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };

    store::insert_request(request);
    if let Some(dedup_key_value) = dedup_key {
        store::insert_dedup_key(&caller, &dedup_key_value, &request_id, timestamp_ns);
    }
    store::append_audit_event(AuditEvent {
        request_id: request_id.clone(),
        event_type: AuditEventType::RequestCreated,
        from_status: None,
        to_status: Some(RequestStatus::Created),
        reason_code: ReasonCode::REQUEST_CREATED.to_string(),
        actor: caller,
        timestamp_ns,
    });

    let target_status = match policy_decision {
        PolicyDecision::AutoApprove => RequestStatus::Approved,
        PolicyDecision::Escalate => RequestStatus::PendingApproval,
        PolicyDecision::Deny => RequestStatus::Rejected,
    };

    let final_status = transition_request(
        &request_id,
        target_status,
        caller,
        timestamp_ns,
        policy_explain.reason_code.clone(),
    )?;

    Ok(SubmitAgentWalletRequestResponse {
        request_id,
        status: final_status,
        policy_decision,
        policy_explain,
    })
}

pub(crate) async fn build_x402_payment_header_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: BuildX402PaymentHeaderInput,
) -> ApiResult<BuildX402PaymentHeaderResponse> {
    let Some(mut request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    if caller != request.agent_principal {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::UNAUTHORIZED_SIGNER.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_SIGNER,
            "caller is not authorized to build x402 header",
        ));
    }

    ensure_active_agent_with_audit(caller, &input.request_id, &request.status, timestamp_ns)?;

    let Some(mut x402_context) = request.x402_payment.clone() else {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&request.status, &RequestStatus::SignedPaymentPayload),
            "request is not an x402 request",
        ));
    };

    if request.status == RequestStatus::SignedPaymentPayload {
        let Some(payment_header) = x402_context.retry_artifacts.payment_header else {
            return Err(ApiError::new(
                ReasonCode::invalid_transition(
                    &RequestStatus::SignedPaymentPayload,
                    &RequestStatus::SignedPaymentPayload,
                ),
                "x402 payment header missing",
            ));
        };

        return Ok(BuildX402PaymentHeaderResponse {
            request_id: input.request_id,
            status: RequestStatus::SignedPaymentPayload,
            payment_header,
        });
    }

    if request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&request.status, &RequestStatus::SignedPaymentPayload),
            "request is not ready for x402 header building",
        ));
    }

    if x402_context.max_timeout_seconds > 0 {
        let timeout_ns = x402_context
            .max_timeout_seconds
            .saturating_mul(1_000_000_000);
        let deadline_ns = request.created_at_ns.saturating_add(timeout_ns);
        if timestamp_ns > deadline_ns {
            return Err(ApiError::new(
                ReasonCode::X402_TIMEOUT_EXCEEDED,
                format!(
                    "x402 payment header build exceeded maxTimeoutSeconds={}",
                    x402_context.max_timeout_seconds
                ),
            ));
        }
    }

    validate_x402_field_size("nonce", &input.nonce, MAX_X402_NONCE_BYTES)?;
    if store::has_x402_nonce(caller, &input.nonce, timestamp_ns) {
        return Err(ApiError::new(
            ReasonCode::X402_NONCE_REPLAY,
            "x402 nonce has already been used",
        ));
    }

    let selected_route = X402AcceptedRoute {
        scheme: "exact".to_string(),
        network: x402_context.network.clone(),
        amount: x402_context.amount,
        asset: x402_context.asset.clone(),
        pay_to: x402_context.pay_to.clone(),
        max_timeout_seconds: x402_context.max_timeout_seconds,
        extra: None,
    };

    let trusted_capabilities = input
        .supported_capabilities
        .iter()
        .map(|capability| X402Capability {
            scheme: capability.scheme.clone(),
            network: capability.network.clone(),
        })
        .collect::<Vec<_>>();
    let pinned_facilitators = vec![x402_context.facilitator_url.clone()];

    validate_facilitator_support(
        &input.facilitator_url,
        &pinned_facilitators,
        &trusted_capabilities,
        &selected_route,
    )
    .map_err(|error| ApiError::new(error.reason_code, error.message))?;

    if !facilitator_urls_match(&input.facilitator_url, &x402_context.facilitator_url) {
        return Err(ApiError::new(
            ReasonCode::X402_UNPINNED_FACILITATOR,
            "facilitator URL mismatch for request",
        ));
    }

    let canonical_payload =
        build_payment_canonical_payload(&input.request_id, &selected_route, &input.nonce);
    let message_hash = hash_message_sha256(&canonical_payload);
    let signature_hex = sign_message_hash_for_agent(caller, &message_hash).await?;
    let payment_header = build_payment_header(signature_hex.trim_start_matches("0x"));
    validate_x402_field_size(
        "payment_header",
        &payment_header,
        MAX_X402_PAYMENT_HEADER_BYTES,
    )?;
    store::record_x402_nonce(caller, &input.nonce, &input.request_id, timestamp_ns).map_err(
        |_| {
            ApiError::new(
                ReasonCode::X402_NONCE_REPLAY,
                "x402 nonce has already been used",
            )
        },
    )?;
    x402_context.retry_artifacts.payment_header = Some(payment_header.clone());
    request.x402_payment = Some(x402_context);
    request.updated_at_ns = timestamp_ns;
    store::update_request(request);

    let status = transition_request(
        &input.request_id,
        RequestStatus::SignedPaymentPayload,
        caller,
        timestamp_ns,
        ReasonCode::X402_PAYMENT_HEADER_BUILT.to_string(),
    )?;

    Ok(BuildX402PaymentHeaderResponse {
        request_id: input.request_id,
        status,
        payment_header,
    })
}

pub(crate) fn submit_x402_payment_result_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitX402PaymentResultInput,
) -> ApiResult<RequestStatus> {
    if let Some(payment_response) = input.payment_response.as_ref() {
        validate_x402_field_size(
            "payment_response",
            payment_response,
            MAX_X402_PAYMENT_RESPONSE_BYTES,
        )?;
    }
    if let Some(failure_detail) = input.failure_detail.as_ref() {
        validate_x402_field_size(
            "failure_detail",
            failure_detail,
            MAX_X402_FAILURE_DETAIL_BYTES,
        )?;
    }

    let Some(request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    if caller != request.agent_principal {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::UNAUTHORIZED_CALLBACK_CALLER.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
            "caller is not authorized to submit x402 result",
        ));
    }

    ensure_active_agent_with_audit(caller, &input.request_id, &request.status, timestamp_ns)?;

    if request.x402_payment.is_none() {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &request.status,
                &RequestStatus::SubmittedWithPaymentHeader,
            ),
            "request is not an x402 request",
        ));
    }

    if store::has_x402_result_submission(
        caller,
        &input.request_id,
        &input.submission_id,
        timestamp_ns,
    ) {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::ReplayRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::X402_RESULT_REPLAY.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::X402_RESULT_REPLAY,
            "x402 result submission id already used",
        ));
    }

    if request.status != RequestStatus::SignedPaymentPayload
        && request.status != RequestStatus::SubmittedWithPaymentHeader
    {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &request.status,
                &RequestStatus::SubmittedWithPaymentHeader,
            ),
            "request is not ready for x402 result finalization",
        ));
    }

    store::record_x402_result_submission(
        caller,
        &input.request_id,
        &input.submission_id,
        timestamp_ns,
    )
    .map_err(|_| {
        ApiError::new(
            ReasonCode::X402_RESULT_REPLAY,
            "x402 result submission id already used",
        )
    })?;

    if request.status == RequestStatus::SignedPaymentPayload {
        transition_request(
            &input.request_id,
            RequestStatus::SubmittedWithPaymentHeader,
            caller,
            timestamp_ns,
            ReasonCode::X402_PAYMENT_HEADER_SUBMITTED.to_string(),
        )?;
    }

    let (target_status, reason_code) = match input.result {
        X402PaymentResult::PaidAndDelivered => (
            RequestStatus::PaidAndDelivered,
            ReasonCode::X402_PAID_AND_DELIVERED.to_string(),
        ),
        X402PaymentResult::PaymentFailed => {
            let mapped_reason = match input.failure_source {
                Some(X402PaymentFailureSource::Facilitator) => {
                    ReasonCode::X402_FACILITATOR_ERROR.to_string()
                }
                Some(X402PaymentFailureSource::ProtectedResource) => {
                    ReasonCode::X402_PROTECTED_RESOURCE_ERROR.to_string()
                }
                None => ReasonCode::X402_PAYMENT_FAILED.to_string(),
            };
            (RequestStatus::PaymentFailed, mapped_reason)
        }
    };

    let status = transition_request(
        &input.request_id,
        target_status,
        caller,
        timestamp_ns,
        reason_code.clone(),
    )?;

    if let Some(mut updated_request) = store::get_request(&input.request_id) {
        if let Some(mut x402_context) = updated_request.x402_payment.clone() {
            x402_context.retry_artifacts.payment_response = input.payment_response;
            updated_request.x402_payment = Some(x402_context);
        }

        if status == RequestStatus::PaymentFailed {
            let detail = input
                .failure_detail
                .unwrap_or_else(|| "unknown_failure".to_string());
            updated_request.terminal_reason = Some(format!("{reason_code}:{detail}"));
        }

        updated_request.updated_at_ns = timestamp_ns;
        store::update_request(updated_request);
    }

    Ok(status)
}

pub(crate) fn submit_request_approval_internal(
    caller: Principal,
    timestamp_ns: u64,
    request_id: String,
    decision: ApprovalDecision,
) -> ApiResult<RequestStatus> {
    let Some(current_status) = store::get_request(&request_id).map(|request| request.status) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    if !store::is_approver(&caller) {
        store::append_audit_event(AuditEvent {
            request_id: request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(current_status.clone()),
            to_status: Some(current_status),
            reason_code: ReasonCode::UNAUTHORIZED_APPROVER.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_APPROVER,
            "caller is not an approver",
        ));
    }

    let (target_status, reason_code) = match decision {
        ApprovalDecision::Approve => (RequestStatus::Approved, ReasonCode::APPROVAL_APPROVED),
        ApprovalDecision::Reject => (RequestStatus::Rejected, ReasonCode::APPROVAL_REJECTED),
    };

    transition_request(
        &request_id,
        target_status,
        caller,
        timestamp_ns,
        reason_code.to_string(),
    )
}

pub(crate) fn controller_cancel_request_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: ControllerCancelRequestInput,
) -> ApiResult<RequestStatus> {
    ensure_controller(caller, is_controller)?;

    let status = transition_request(
        &input.request_id,
        RequestStatus::Cancelled,
        caller,
        timestamp_ns,
        ReasonCode::CONTROLLER_REQUEST_TERMINALIZED.to_string(),
    )?;

    if let Some(reason) = input.reason {
        if let Some(mut request) = store::get_request(&input.request_id) {
            request.terminal_reason = Some(format!(
                "{}:{reason}",
                ReasonCode::CONTROLLER_REQUEST_TERMINALIZED
            ));
            request.updated_at_ns = timestamp_ns;
            store::update_request(request);
        }
    }

    Ok(status)
}

pub(crate) async fn get_signed_payload_internal(
    caller: Principal,
    timestamp_ns: u64,
    request_id: String,
) -> ApiResult<GetSignedPayloadResponse> {
    let Some(mut request) = store::get_request(&request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    if caller != request.agent_principal {
        store::append_audit_event(AuditEvent {
            request_id: request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::UNAUTHORIZED_SIGNER.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_SIGNER,
            "caller is not authorized to get signed payload",
        ));
    }

    ensure_active_agent_with_audit(caller, &request_id, &request.status, timestamp_ns)?;

    if request.status == RequestStatus::Processing {
        let Some(signed_payload) = request.signed_payload.clone() else {
            return Err(ApiError::new(
                ReasonCode::invalid_transition(
                    &RequestStatus::Processing,
                    &RequestStatus::Processing,
                ),
                "signed payload missing for processing request",
            ));
        };

        return Ok(GetSignedPayloadResponse {
            request_id,
            status: RequestStatus::Processing,
            signed_payload,
        });
    }

    if request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&request.status, &RequestStatus::Processing),
            "request is not ready for signing",
        ));
    }

    if let Err(error) = validate_preflight(&request.intent) {
        let _ = transition_request(
            &request_id,
            RequestStatus::Failed,
            caller,
            timestamp_ns,
            error.reason_code.clone(),
        );
        return Err(ApiError::new(error.reason_code, error.message));
    }

    let canonical_payload = build_signed_payload_canonical_payload(&request);
    let message_hash = hash_message_sha256(&canonical_payload);
    let signature_hex = sign_message_hash_for_agent(caller, &message_hash).await?;
    let signed_payload = SignedPayload {
        canonical_payload,
        signature_hex,
    };
    request.signed_payload = Some(signed_payload.clone());
    request.updated_at_ns = timestamp_ns;
    store::update_request(request);

    let status = transition_request(
        &request_id,
        RequestStatus::Processing,
        caller,
        timestamp_ns,
        ReasonCode::SIGNED_PAYLOAD_ISSUED.to_string(),
    )?;

    Ok(GetSignedPayloadResponse {
        request_id,
        status,
        signed_payload,
    })
}

pub(crate) fn submit_tx_hash_callback_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitTxHashCallbackInput,
) -> ApiResult<RequestStatus> {
    let Some(mut request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    if caller != request.agent_principal {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::UNAUTHORIZED_CALLBACK_CALLER.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
            "caller is not authorized to submit callbacks",
        ));
    }

    ensure_active_agent_with_audit(caller, &input.request_id, &request.status, timestamp_ns)?;

    if request.status != RequestStatus::Processing {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&request.status, &RequestStatus::Processing),
            "request is not in processing state",
        ));
    }

    if !is_valid_tx_hash(&input.tx_hash) {
        return Err(ApiError::new(
            ReasonCode::REPLAY_TX_HASH,
            "invalid tx hash format",
        ));
    }

    if request.tx_hash.is_some() {
        return Err(ApiError::new(
            ReasonCode::TX_HASH_ALREADY_RECORDED,
            "tx hash already recorded for request",
        ));
    }

    if store::record_tx_hash(&input.tx_hash, &input.request_id, timestamp_ns).is_err() {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::ReplayRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::REPLAY_TX_HASH.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::REPLAY_TX_HASH,
            "tx hash already used by another request",
        ));
    }

    request.tx_hash = Some(input.tx_hash);
    request.updated_at_ns = timestamp_ns;
    store::update_request(request);
    store::append_audit_event(AuditEvent {
        request_id: input.request_id,
        event_type: AuditEventType::ExecutionMetadataUpdated,
        from_status: Some(RequestStatus::Processing),
        to_status: Some(RequestStatus::Processing),
        reason_code: ReasonCode::TX_HASH_RECORDED.to_string(),
        actor: caller,
        timestamp_ns,
    });

    Ok(RequestStatus::Processing)
}

pub(crate) fn submit_tx_finality_callback_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitTxFinalityCallbackInput,
) -> ApiResult<RequestStatus> {
    let Some(request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    if caller != request.agent_principal {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::UNAUTHORIZED_CALLBACK_CALLER.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
            "caller is not authorized to submit callbacks",
        ));
    }

    ensure_active_agent_with_audit(caller, &input.request_id, &request.status, timestamp_ns)?;

    if request.tx_hash.is_none() {
        return Err(ApiError::new(
            ReasonCode::TX_HASH_REQUIRED_FOR_FINALITY,
            "tx hash must be submitted before finality callback",
        ));
    }

    let (target_status, reason_code) = match input.status {
        TxFinalityStatus::Confirmed => {
            (RequestStatus::Confirmed, ReasonCode::TX_FINALITY_CONFIRMED)
        }
        TxFinalityStatus::Failed => (RequestStatus::Failed, ReasonCode::TX_FINALITY_FAILED),
        TxFinalityStatus::Cancelled => {
            (RequestStatus::Cancelled, ReasonCode::TX_FINALITY_CANCELLED)
        }
    };

    let status = transition_request(
        &input.request_id,
        target_status,
        caller,
        timestamp_ns,
        reason_code.to_string(),
    )?;

    if let Some(mut updated_request) = store::get_request(&input.request_id) {
        updated_request.terminal_block_number = input.block_number;
        updated_request.terminal_reason = input.reason;
        updated_request.updated_at_ns = timestamp_ns;
        store::update_request(updated_request);
    }

    Ok(status)
}

pub(crate) fn get_request_internal(request_id: String) -> ApiResult<GetRequestResponse> {
    let Some(request) = store::get_request(&request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    Ok(GetRequestResponse {
        request,
        audit_events: store::get_audit_events(&request_id),
    })
}

pub(crate) fn list_pending_approvals_internal(
    pagination: Option<PaginationInput>,
) -> ListPendingApprovalsResponse {
    let all_pending_ids = store::pending_approval_ids();

    let offset = pagination
        .as_ref()
        .and_then(|input| input.offset)
        .unwrap_or_default() as usize;
    let limit = pagination
        .as_ref()
        .and_then(|input| input.limit)
        .unwrap_or(50) as usize;

    let items = all_pending_ids
        .iter()
        .skip(offset)
        .take(limit)
        .filter_map(|request_id| {
            store::get_request(request_id).map(|request| PendingApprovalItem {
                request_id: request_id.clone(),
                agent_principal: request.agent_principal,
                created_at_ns: request.created_at_ns,
                updated_at_ns: request.updated_at_ns,
            })
        })
        .collect::<Vec<_>>();

    ListPendingApprovalsResponse {
        items,
        total: all_pending_ids.len() as u64,
    }
}

pub(crate) fn create_policy_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: CreatePolicyInput,
) -> ApiResult<CreatePolicyResponse> {
    ensure_controller(caller, is_controller)?;

    let policy_id = store::next_policy_id();
    let head = PolicyHead {
        policy_id: policy_id.clone(),
        owner_id: input.owner_id,
        chain_type: input.chain_type,
        status: PolicyLifecycleStatus::Active,
        active_version: 1,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };
    let version = PolicyVersionRecord {
        policy_id,
        version: 1,
        spec: input.spec,
        created_by: caller,
        created_at_ns: timestamp_ns,
    };

    store::insert_policy_head(head.clone());
    store::insert_policy_version(version.clone());

    Ok(CreatePolicyResponse { head, version })
}

pub(crate) fn submit_policy_change_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitPolicyChangeInput,
) -> ApiResult<SubmitPolicyChangeResponse> {
    let Some(head) = store::get_policy_head(&input.policy_id) else {
        return Err(ApiError::new(
            ReasonCode::policy_not_found(&input.policy_id),
            format!("policy {} not found", input.policy_id),
        ));
    };
    ensure_policy_owner(caller, head.owner_id)?;

    if store::get_policy_version(&input.policy_id, input.base_version).is_none() {
        return Err(ApiError::new(
            ReasonCode::policy_not_found(&input.policy_id),
            format!(
                "policy {} base version {} not found",
                input.policy_id, input.base_version
            ),
        ));
    }

    let change_request = PolicyChangeRequestRecord {
        change_id: store::next_policy_change_id(),
        policy_id: input.policy_id,
        base_version: input.base_version,
        proposed_spec: input.proposed_spec,
        explanation: input.explanation,
        proposed_by: caller,
        status: PolicyChangeStatus::Pending,
        decided_by: None,
        created_at_ns: timestamp_ns,
        decided_at_ns: None,
    };

    store::insert_policy_change_request(change_request.clone());
    Ok(SubmitPolicyChangeResponse { change_request })
}

pub(crate) fn approve_policy_change_internal(
    caller: Principal,
    timestamp_ns: u64,
    change_id: String,
    decision: ApprovalDecision,
) -> ApiResult<PolicyChangeRequestRecord> {
    if !store::is_approver(&caller) {
        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_APPROVER,
            "caller is not an approver",
        ));
    }

    let Some(mut change_request) = store::get_policy_change_request(&change_id) else {
        return Err(ApiError::new(
            ReasonCode::POLICY_CHANGE_NOT_FOUND,
            format!("policy change {change_id} not found"),
        ));
    };

    if change_request.status != PolicyChangeStatus::Pending {
        return Err(ApiError::new(
            ReasonCode::POLICY_CHANGE_NOT_PENDING,
            "policy change is not pending",
        ));
    }

    let Some(mut head) = store::get_policy_head(&change_request.policy_id) else {
        return Err(ApiError::new(
            ReasonCode::policy_not_found(&change_request.policy_id),
            format!("policy {} not found", change_request.policy_id),
        ));
    };

    if head.active_version != change_request.base_version {
        return Err(ApiError::new(
            ReasonCode::POLICY_CHANGE_STALE_BASE_VERSION,
            format!(
                "expected base {}, current {}",
                change_request.base_version, head.active_version
            ),
        ));
    }

    change_request.decided_by = Some(caller);
    change_request.decided_at_ns = Some(timestamp_ns);

    match decision {
        ApprovalDecision::Approve => {
            let next_version = head.active_version.saturating_add(1);
            store::insert_policy_version(PolicyVersionRecord {
                policy_id: change_request.policy_id.clone(),
                version: next_version,
                spec: change_request.proposed_spec.clone(),
                created_by: caller,
                created_at_ns: timestamp_ns,
            });
            head.active_version = next_version;
            head.updated_at_ns = timestamp_ns;
            store::update_policy_head(head);
            change_request.status = PolicyChangeStatus::Approved;
        }
        ApprovalDecision::Reject => {
            change_request.status = PolicyChangeStatus::Rejected;
        }
    }

    store::update_policy_change_request(change_request.clone());
    Ok(change_request)
}

pub(crate) fn set_agent_policy_binding_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: SetAgentPolicyBindingInput,
) -> ApiResult<AgentPolicyBinding> {
    ensure_controller(caller, is_controller)?;
    if input.policy_ids.is_empty() {
        return Err(ApiError::new(
            "empty_policy_binding",
            "policy_ids cannot be empty",
        ));
    }

    for policy_id in &input.policy_ids {
        let Some(head) = store::get_policy_head(policy_id) else {
            return Err(ApiError::new(
                ReasonCode::policy_not_found(policy_id),
                format!("policy {policy_id} not found"),
            ));
        };

        if head.status != PolicyLifecycleStatus::Active {
            return Err(ApiError::new(
                ReasonCode::policy_inactive(policy_id),
                format!("policy {policy_id} is inactive"),
            ));
        }

        if head.chain_type != ChainType::Evm {
            return Err(ApiError::new(
                ReasonCode::policy_binding_chain_mismatch(policy_id),
                format!("policy {policy_id} chain mismatch"),
            ));
        }
    }

    let binding = AgentPolicyBinding {
        agent_id: input.agent_id,
        policy_ids: input.policy_ids,
        updated_at_ns: timestamp_ns,
    };

    store::set_agent_policy_binding(binding.clone());
    Ok(binding)
}

pub(crate) fn get_agent_policy_binding_internal(agent_id: String) -> ApiResult<AgentPolicyBinding> {
    store::get_agent_policy_binding(&agent_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_binding_not_found(&agent_id),
            format!("policy binding not found for agent {agent_id}"),
        )
    })
}

pub(crate) fn get_policy_internal(policy_id: String) -> ApiResult<PolicyHead> {
    store::get_policy_head(&policy_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_not_found(&policy_id),
            format!("policy {policy_id} not found"),
        )
    })
}

pub(crate) fn get_policy_version_internal(
    policy_id: String,
    version: Option<u64>,
) -> ApiResult<PolicyVersionRecord> {
    let Some(head) = store::get_policy_head(&policy_id) else {
        return Err(ApiError::new(
            ReasonCode::policy_not_found(&policy_id),
            format!("policy {policy_id} not found"),
        ));
    };

    let selected_version = version.unwrap_or(head.active_version);
    store::get_policy_version(&policy_id, selected_version).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_not_found(&policy_id),
            format!("policy {policy_id} version {selected_version} not found"),
        )
    })
}

pub(crate) fn deactivate_policy_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: UpdatePolicyLifecycleInput,
) -> ApiResult<PolicyHead> {
    let Some(mut head) = store::get_policy_head(&input.policy_id) else {
        return Err(ApiError::new(
            ReasonCode::policy_not_found(&input.policy_id),
            format!("policy {} not found", input.policy_id),
        ));
    };
    ensure_policy_owner(caller, head.owner_id)?;

    if head.status == PolicyLifecycleStatus::Inactive {
        return Err(ApiError::new(
            ReasonCode::policy_already_inactive(&head.policy_id),
            format!("policy {} is already inactive", head.policy_id),
        ));
    }

    head.status = PolicyLifecycleStatus::Inactive;
    head.updated_at_ns = timestamp_ns;
    store::update_policy_head(head.clone());
    Ok(head)
}

pub(crate) fn activate_policy_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: UpdatePolicyLifecycleInput,
) -> ApiResult<PolicyHead> {
    let Some(mut head) = store::get_policy_head(&input.policy_id) else {
        return Err(ApiError::new(
            ReasonCode::policy_not_found(&input.policy_id),
            format!("policy {} not found", input.policy_id),
        ));
    };
    ensure_policy_owner(caller, head.owner_id)?;

    if head.status == PolicyLifecycleStatus::Active {
        return Err(ApiError::new(
            ReasonCode::policy_already_active(&head.policy_id),
            format!("policy {} is already active", head.policy_id),
        ));
    }

    head.status = PolicyLifecycleStatus::Active;
    head.updated_at_ns = timestamp_ns;
    store::update_policy_head(head.clone());
    Ok(head)
}

pub(crate) fn list_policies_internal(
    status: Option<PolicyLifecycleStatus>,
    pagination: Option<PaginationInput>,
) -> ListPoliciesResponse {
    let all_matching = store::list_policy_heads()
        .into_iter()
        .filter(|policy| {
            status
                .as_ref()
                .map(|expected| policy.status == *expected)
                .unwrap_or(true)
        })
        .collect::<Vec<_>>();

    let offset = pagination
        .as_ref()
        .and_then(|input| input.offset)
        .unwrap_or_default() as usize;
    let limit = pagination
        .as_ref()
        .and_then(|input| input.limit)
        .unwrap_or(50) as usize;

    let items = all_matching
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    ListPoliciesResponse {
        items,
        total: all_matching.len() as u64,
    }
}

pub(crate) fn list_policy_change_requests_internal(
    status: Option<PolicyChangeStatus>,
    pagination: Option<PaginationInput>,
) -> ListPolicyChangeRequestsResponse {
    let all_matching = store::list_policy_change_requests()
        .into_iter()
        .filter(|change| {
            status
                .as_ref()
                .map(|expected| change.status == *expected)
                .unwrap_or(true)
        })
        .collect::<Vec<_>>();

    let offset = pagination
        .as_ref()
        .and_then(|input| input.offset)
        .unwrap_or_default() as usize;
    let limit = pagination
        .as_ref()
        .and_then(|input| input.limit)
        .unwrap_or(50) as usize;

    let items = all_matching
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    ListPolicyChangeRequestsResponse {
        items,
        total: all_matching.len() as u64,
    }
}

pub(crate) fn list_policy_versions_internal(
    policy_id: String,
    pagination: Option<PaginationInput>,
) -> ListPolicyVersionsResponse {
    let all_versions = store::list_policy_versions(&policy_id);
    let offset = pagination
        .as_ref()
        .and_then(|input| input.offset)
        .unwrap_or_default() as usize;
    let limit = pagination
        .as_ref()
        .and_then(|input| input.limit)
        .unwrap_or(50) as usize;

    let items = all_versions
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    ListPolicyVersionsResponse {
        items,
        total: all_versions.len() as u64,
    }
}

pub(crate) fn simulate_policy_decision_internal(
    input: SimulatePolicyDecisionInput,
) -> ApiResult<PolicyExplain> {
    if input.policy_ids.is_empty() {
        return Err(ApiError::new(
            "empty_policy_binding",
            "policy_ids cannot be empty",
        ));
    }

    let tx_ctx = extract_tx_context(&input.intent)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let loaded_specs = store::load_active_policy_specs(&input.policy_ids, ChainType::Evm)
        .map_err(map_policy_load_error)?;
    let specs = loaded_specs
        .iter()
        .map(|(policy_id, spec)| (policy_id.clone(), spec))
        .collect::<Vec<_>>();

    Ok(evaluate_policy_specs(&input.method, &specs, &tx_ctx))
}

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

fn parse_chain_id_from_eip155_network(network: &str) -> ApiResult<u64> {
    let Some(raw_chain_id) = network.strip_prefix("eip155:") else {
        return Err(ApiError::new(
            ReasonCode::X402_UNSUPPORTED_NETWORK,
            format!("unsupported network format: {network}"),
        ));
    };

    raw_chain_id.parse::<u64>().map_err(|_| {
        ApiError::new(
            ReasonCode::X402_UNSUPPORTED_NETWORK,
            format!("unsupported network chain id: {network}"),
        )
    })
}

fn is_caller_controller(caller: Principal) -> bool {
    ic_cdk::api::is_controller(&caller)
}

async fn sign_message_hash_for_agent(
    agent_principal: Principal,
    message_hash: &[u8; 32],
) -> ApiResult<String> {
    #[cfg(not(test))]
    {
        let derivation_path = vec![
            b"agent-wallet".to_vec(),
            agent_principal.as_slice().to_vec(),
        ];
        let mut last_error: Option<ic_cdk::management_canister::SignCallError> = None;

        for key_name in ECDSA_KEY_NAME_CANDIDATES {
            let args = ic_cdk::management_canister::SignWithEcdsaArgs {
                message_hash: message_hash.to_vec(),
                derivation_path: derivation_path.clone(),
                key_id: ic_cdk::management_canister::EcdsaKeyId {
                    curve: ic_cdk::management_canister::EcdsaCurve::Secp256k1,
                    name: key_name.to_string(),
                },
            };

            match ic_cdk::management_canister::sign_with_ecdsa(&args).await {
                Ok(result) => return Ok(format!("0x{}", hex_encode(&result.signature))),
                Err(err) => {
                    let invalid_key_name = matches!(
                        &err,
                        ic_cdk::management_canister::SignCallError::SignCostError(
                            ic_cdk::api::SignCostError::InvalidKeyName
                        )
                    );

                    if !invalid_key_name {
                        return Err(ApiError::new(
                            ReasonCode::SIGNING_FAILED,
                            format!("failed to sign message hash: {err:?}"),
                        ));
                    }

                    last_error = Some(err);
                }
            }
        }

        Err(ApiError::new(
            ReasonCode::SIGNING_FAILED,
            format!("failed to sign message hash with available ECDSA keys: {last_error:?}"),
        ))
    }

    #[cfg(test)]
    {
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(message_hash);
        signature[32..].copy_from_slice(message_hash);
        let _ = agent_principal;
        Ok(format!("0x{}", hex_encode(&signature)))
    }
}

pub(crate) fn create_agent_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: CreateAgentInput,
) -> ApiResult<CreateAgentResponse> {
    ensure_controller(caller, is_controller)?;

    if store::agent_exists_for_principal(&input.principal) {
        return Err(ApiError::new(
            ReasonCode::AGENT_ALREADY_EXISTS_FOR_PRINCIPAL,
            format!("agent already exists for principal {}", input.principal),
        ));
    }

    let agent = AgentRecord {
        agent_id: store::next_agent_id(),
        principal: input.principal,
        label: input.label,
        metadata: input.metadata,
        status: AgentStatus::Active,
        policy_binding: input.policy_binding,
        invited_by: None,
        invite_id: None,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };

    store::insert_agent(agent.clone());
    Ok(CreateAgentResponse { agent })
}

pub(crate) fn create_agent_invite_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: CreateAgentInviteInput,
    random_seed: Vec<u8>,
) -> ApiResult<CreateAgentInviteResponse> {
    ensure_controller(caller, is_controller)?;

    let invite_id = store::next_invite_id();
    let invite_secret = build_invite_secret(&random_seed, &invite_id);

    let invite = AgentInvite {
        invite_id: invite_id.clone(),
        secret_hash: hash_invite_secret(&invite_secret),
        created_by: caller,
        expected_principal: input.expected_principal,
        label: input.label,
        metadata: input.metadata,
        policy_binding: input.policy_binding,
        status: InviteStatus::Pending,
        expires_at_ns: input.expires_at_ns,
        claimed_by: None,
        claimed_at_ns: None,
        revoked_at_ns: None,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };

    store::insert_invite(invite);

    Ok(CreateAgentInviteResponse {
        invite_id,
        invite_secret,
        status: InviteStatus::Pending,
        expires_at_ns: input.expires_at_ns,
    })
}

pub(crate) fn claim_agent_invite_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: ClaimAgentInviteInput,
) -> ApiResult<ClaimAgentInviteResponse> {
    let Some(mut invite) = refresh_invite(&input.invite_id, timestamp_ns) else {
        return Err(ApiError::new(
            ReasonCode::INVITE_NOT_FOUND,
            format!("invite {} not found", input.invite_id),
        ));
    };

    match invite.status {
        InviteStatus::Pending => {}
        InviteStatus::Claimed => {
            return Err(ApiError::new(
                ReasonCode::INVITE_ALREADY_CLAIMED,
                "invite has already been claimed",
            ));
        }
        InviteStatus::Revoked => {
            return Err(ApiError::new(
                ReasonCode::INVITE_REVOKED,
                "invite has been revoked",
            ));
        }
        InviteStatus::Expired => {
            return Err(ApiError::new(
                ReasonCode::INVITE_EXPIRED,
                "invite has expired",
            ));
        }
    }

    if let Some(expected_principal) = invite.expected_principal {
        if expected_principal != caller {
            return Err(ApiError::new(
                ReasonCode::INVITE_PRINCIPAL_MISMATCH,
                "caller does not match expected invite principal",
            ));
        }
    }

    if !verify_invite_secret(&invite.secret_hash, &input.invite_secret) {
        return Err(ApiError::new(
            ReasonCode::INVITE_SECRET_MISMATCH,
            "invite secret does not match",
        ));
    }

    if store::agent_exists_for_principal(&caller) {
        return Err(ApiError::new(
            ReasonCode::AGENT_ALREADY_EXISTS_FOR_PRINCIPAL,
            format!("agent already exists for principal {caller}"),
        ));
    }

    let agent = AgentRecord {
        agent_id: store::next_agent_id(),
        principal: caller,
        label: input
            .label_override
            .or_else(|| invite.label.clone())
            .unwrap_or_else(|| "agent".to_string()),
        metadata: invite.metadata.clone(),
        status: AgentStatus::Active,
        policy_binding: invite.policy_binding.clone(),
        invited_by: Some(invite.created_by),
        invite_id: Some(invite.invite_id.clone()),
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };
    store::insert_agent(agent.clone());

    invite
        .transition_to(InviteStatus::Claimed, timestamp_ns)
        .map_err(|error| ApiError::new(error.reason_code, "invalid invite transition"))?;
    invite.claimed_by = Some(caller);
    invite.claimed_at_ns = Some(timestamp_ns);
    store::update_invite(invite.clone());

    Ok(ClaimAgentInviteResponse {
        agent,
        invite_status: invite.status,
    })
}

pub(crate) fn revoke_agent_invite_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    invite_id: String,
) -> ApiResult<InviteStatus> {
    ensure_controller(caller, is_controller)?;

    let Some(mut invite) = refresh_invite(&invite_id, timestamp_ns) else {
        return Err(ApiError::new(
            ReasonCode::INVITE_NOT_FOUND,
            format!("invite {invite_id} not found"),
        ));
    };

    match invite.status {
        InviteStatus::Pending => {
            invite
                .transition_to(InviteStatus::Revoked, timestamp_ns)
                .map_err(|error| ApiError::new(error.reason_code, "invalid invite transition"))?;
            invite.revoked_at_ns = Some(timestamp_ns);
            store::update_invite(invite.clone());
            Ok(invite.status)
        }
        InviteStatus::Claimed => Err(ApiError::new(
            ReasonCode::INVITE_ALREADY_CLAIMED,
            "invite has already been claimed",
        )),
        InviteStatus::Revoked => Err(ApiError::new(
            ReasonCode::INVITE_REVOKED,
            "invite is already revoked",
        )),
        InviteStatus::Expired => Err(ApiError::new(
            ReasonCode::INVITE_EXPIRED,
            "invite has already expired",
        )),
    }
}

pub(crate) fn update_agent_status_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    agent_id: String,
    target_status: AgentStatus,
) -> ApiResult<AgentStatus> {
    ensure_controller(caller, is_controller)?;

    let Some(mut agent) = store::get_agent(&agent_id) else {
        return Err(ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent {agent_id} not found"),
        ));
    };

    agent
        .transition_to(target_status, timestamp_ns)
        .map_err(|error| ApiError::new(error.reason_code, "invalid agent transition"))?;
    store::update_agent(agent.clone());

    Ok(agent.status)
}

pub(crate) fn get_agent_internal(agent_id: String) -> ApiResult<GetAgentResponse> {
    let Some(agent) = store::get_agent(&agent_id) else {
        return Err(ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent {agent_id} not found"),
        ));
    };

    Ok(GetAgentResponse { agent })
}

pub(crate) fn get_agent_by_principal_internal(principal: Principal) -> ApiResult<GetAgentResponse> {
    let Some(agent) = store::get_agent_by_principal(&principal) else {
        return Err(ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent not found for principal {principal}"),
        ));
    };

    Ok(GetAgentResponse { agent })
}

pub(crate) fn list_agents_internal(
    status: Option<AgentStatus>,
    pagination: Option<PaginationInput>,
) -> ListAgentsResponse {
    let all_matching = store::list_agent_ids()
        .into_iter()
        .filter_map(|agent_id| store::get_agent(&agent_id))
        .filter(|agent| {
            status
                .as_ref()
                .map(|expected| agent.status == *expected)
                .unwrap_or(true)
        })
        .collect::<Vec<_>>();

    let offset = pagination
        .as_ref()
        .and_then(|input| input.offset)
        .unwrap_or_default() as usize;
    let limit = pagination
        .as_ref()
        .and_then(|input| input.limit)
        .unwrap_or(50) as usize;

    let items = all_matching
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    ListAgentsResponse {
        items,
        total: all_matching.len() as u64,
    }
}

pub(crate) fn get_invite_internal(
    timestamp_ns: u64,
    invite_id: String,
) -> ApiResult<GetInviteResponse> {
    let Some(invite) = refresh_invite(&invite_id, timestamp_ns) else {
        return Err(ApiError::new(
            ReasonCode::INVITE_NOT_FOUND,
            format!("invite {invite_id} not found"),
        ));
    };

    Ok(GetInviteResponse {
        invite: invite.to_view(),
    })
}

pub(crate) fn list_pending_invites_internal(
    timestamp_ns: u64,
    pagination: Option<PaginationInput>,
) -> ListInvitesResponse {
    let pending_items = store::list_pending_invite_ids()
        .into_iter()
        .filter_map(|invite_id| refresh_invite(&invite_id, timestamp_ns))
        .filter(|invite| invite.status == InviteStatus::Pending)
        .map(|invite| invite.to_view())
        .collect::<Vec<_>>();

    let offset = pagination
        .as_ref()
        .and_then(|input| input.offset)
        .unwrap_or_default() as usize;
    let limit = pagination
        .as_ref()
        .and_then(|input| input.limit)
        .unwrap_or(50) as usize;

    let items = pending_items
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    ListInvitesResponse {
        items,
        total: pending_items.len() as u64,
    }
}

fn refresh_invite(invite_id: &str, timestamp_ns: u64) -> Option<AgentInvite> {
    let mut invite = store::get_invite(invite_id)?;

    if invite.status == InviteStatus::Pending
        && timestamp_ns > invite.expires_at_ns
        && invite
            .transition_to(InviteStatus::Expired, timestamp_ns)
            .is_ok()
    {
        store::update_invite(invite.clone());
    }

    Some(invite)
}

fn transition_request(
    request_id: &str,
    target_status: RequestStatus,
    actor: Principal,
    timestamp_ns: u64,
    reason_code: String,
) -> ApiResult<RequestStatus> {
    let Some(mut request) = store::get_request(request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    let from_status = request.status.clone();

    match request.transition_to(target_status.clone(), timestamp_ns) {
        Ok(()) => {
            let to_status = request.status.clone();
            let mut reserved_spend_hold = false;
            let mut released_spend_hold = false;

            if to_status == RequestStatus::Approved {
                if let Err(error) = reserve_spend_windows_for_request(&request, timestamp_ns) {
                    store::append_audit_event(AuditEvent {
                        request_id: request_id.to_string(),
                        event_type: AuditEventType::TransitionRejected,
                        from_status: Some(from_status.clone()),
                        to_status: Some(to_status.clone()),
                        reason_code: error.reason_code.clone(),
                        actor,
                        timestamp_ns,
                    });
                    return Err(error);
                }

                reserved_spend_hold = store::reserve_spend_hold(
                    request_id,
                    request.agent_principal,
                    request.intent.amount_for_hold().unwrap_or_default(),
                    timestamp_ns,
                );
            }

            if to_status.is_terminal() {
                match to_status {
                    RequestStatus::Confirmed | RequestStatus::PaidAndDelivered => {
                        settle_spend_windows_for_request(&request, timestamp_ns);
                    }
                    _ => {
                        release_spend_windows_for_request(&request, timestamp_ns);
                    }
                }

                if store::release_spend_hold(request_id, timestamp_ns) {
                    request.spend_hold_released_at_ns = Some(timestamp_ns);
                    released_spend_hold = true;
                }
            }

            store::update_request(request);

            if to_status == RequestStatus::PendingApproval {
                store::insert_pending_approval(request_id);
            }

            if from_status == RequestStatus::PendingApproval
                && matches!(to_status, RequestStatus::Approved | RequestStatus::Rejected)
            {
                store::remove_pending_approval(request_id);
            }

            store::append_audit_event(AuditEvent {
                request_id: request_id.to_string(),
                event_type: AuditEventType::StatusTransition,
                from_status: Some(from_status),
                to_status: Some(to_status.clone()),
                reason_code,
                actor,
                timestamp_ns,
            });

            if reserved_spend_hold {
                store::append_audit_event(AuditEvent {
                    request_id: request_id.to_string(),
                    event_type: AuditEventType::SpendHoldReserved,
                    from_status: Some(to_status.clone()),
                    to_status: Some(to_status.clone()),
                    reason_code: ReasonCode::SPEND_HOLD_RESERVED.to_string(),
                    actor,
                    timestamp_ns,
                });
            }

            if released_spend_hold {
                store::append_audit_event(AuditEvent {
                    request_id: request_id.to_string(),
                    event_type: AuditEventType::SpendHoldReleased,
                    from_status: Some(to_status.clone()),
                    to_status: Some(to_status.clone()),
                    reason_code: ReasonCode::SPEND_HOLD_RELEASED.to_string(),
                    actor,
                    timestamp_ns,
                });
            }

            Ok(to_status)
        }
        Err(error) => {
            store::append_audit_event(AuditEvent {
                request_id: request_id.to_string(),
                event_type: AuditEventType::TransitionRejected,
                from_status: Some(from_status),
                to_status: Some(target_status),
                reason_code: error.reason_code.clone(),
                actor,
                timestamp_ns,
            });

            Err(ApiError::new(
                error.reason_code,
                "illegal status transition",
            ))
        }
    }
}

fn reserve_spend_windows_for_request(
    request: &AgentWalletRequest,
    timestamp_ns: u64,
) -> ApiResult<()> {
    let amount = request.intent.amount_for_hold().unwrap_or_default();
    if amount == 0 {
        return Ok(());
    }

    for (policy_id, aggregation) in request_aggregation_rules(request) {
        if aggregation.metric != "sum(tx.amount)" || aggregation.window_seconds == 0 {
            continue;
        }

        let bucket_start_ns =
            spend_window_bucket_start_ns(request.created_at_ns, aggregation.window_seconds);
        let key = format!("{policy_id}::{}::global::{bucket_start_ns}", aggregation.id);
        let mut aggregate =
            store::get_spend_window_aggregate(&key).unwrap_or(SpendWindowAggregate {
                key: key.clone(),
                amount_reserved: 0,
                amount_settled: 0,
                updated_at_ns: timestamp_ns,
            });

        let projected_total = aggregate
            .amount_reserved
            .saturating_add(aggregate.amount_settled)
            .saturating_add(amount);
        if projected_total > aggregation.limit {
            return Err(ApiError::new(
                "policy_default_deny",
                format!(
                    "spend window exceeded for {policy_id}::{} with amount {amount}",
                    aggregation.id
                ),
            ));
        }

        aggregate.amount_reserved = aggregate.amount_reserved.saturating_add(amount);
        aggregate.updated_at_ns = timestamp_ns;
        store::put_spend_window_aggregate(aggregate);
    }

    Ok(())
}

fn settle_spend_windows_for_request(request: &AgentWalletRequest, timestamp_ns: u64) {
    adjust_spend_windows_for_terminal(request, timestamp_ns, true);
}

fn release_spend_windows_for_request(request: &AgentWalletRequest, timestamp_ns: u64) {
    adjust_spend_windows_for_terminal(request, timestamp_ns, false);
}

fn adjust_spend_windows_for_terminal(
    request: &AgentWalletRequest,
    timestamp_ns: u64,
    settle: bool,
) {
    let amount = request.intent.amount_for_hold().unwrap_or_default();
    if amount == 0 {
        return;
    }

    for (policy_id, aggregation) in request_aggregation_rules(request) {
        if aggregation.metric != "sum(tx.amount)" || aggregation.window_seconds == 0 {
            continue;
        }

        let bucket_start_ns =
            spend_window_bucket_start_ns(request.created_at_ns, aggregation.window_seconds);
        let key = format!("{policy_id}::{}::global::{bucket_start_ns}", aggregation.id);
        let Some(mut aggregate) = store::get_spend_window_aggregate(&key) else {
            continue;
        };

        aggregate.amount_reserved = aggregate.amount_reserved.saturating_sub(amount);
        if settle {
            aggregate.amount_settled = aggregate.amount_settled.saturating_add(amount);
        }
        aggregate.updated_at_ns = timestamp_ns;
        store::put_spend_window_aggregate(aggregate);
    }
}

fn request_aggregation_rules(
    request: &AgentWalletRequest,
) -> Vec<(String, crate::domain::policy::AggregationRule)> {
    let mut out = Vec::new();

    for policy_id in &request.policy_explain.evaluated_policies {
        let Some(head) = store::get_policy_head(policy_id) else {
            continue;
        };
        let Some(version) = store::get_policy_version(policy_id, head.active_version) else {
            continue;
        };

        for aggregation in version.spec.aggregations {
            out.push((policy_id.clone(), aggregation));
        }
    }

    out
}

fn spend_window_bucket_start_ns(timestamp_ns: u64, window_seconds: u64) -> u64 {
    let window_ns = window_seconds.saturating_mul(1_000_000_000);
    if window_ns == 0 {
        return timestamp_ns;
    }
    timestamp_ns.saturating_sub(timestamp_ns % window_ns)
}

ic_cdk::export_candid!();

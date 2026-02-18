use candid::Principal;
use k256::ecdsa::Signature;
#[cfg(not(test))]
use k256::ecdsa::{RecoveryId, VerifyingKey};
use k256::elliptic_curve::sec1::ToEncodedPoint;
use sha3::{Digest, Keccak256};

use crate::api::dto::{
    AgentStatus, ApiError, ApiResult, BuildSignedEvmTransactionInput, BuildX402PaymentHeaderInput,
    BuildX402PaymentHeaderResponse, ClaimAgentInviteInput, ClaimAgentInviteResponse,
    ControllerCancelRequestInput, CreateAgentInput, CreateAgentInviteInput,
    CreateAgentInviteResponse, CreateAgentResponse, CreatePolicyInput, CreatePolicyResponse,
    CreateUserSignupInviteCodeInput, CreateUserSignupInviteCodeResponse, CreateWalletInput,
    CreateWalletResponse, GetAgentResponse, GetInviteResponse, GetMyUserResponse,
    GetRequestResponse, GetWalletResponse, InitArgs, ListInvitesResponse,
    ListPendingApprovalsResponse, ListPoliciesResponse, ListPolicyChangeRequestsResponse,
    ListPolicyVersionsResponse, ListUserSignupInviteCodesResponse, ListWalletRequestsResponse,
    ListWalletsResponse, PaginationInput, PendingApprovalItem, RegisterUserInput,
    RegisterUserResponse, SetWalletPolicyBindingInput, SignupPolicyResponse,
    SimulatePolicyDecisionInput, SubmitAgentWalletRequestInput, SubmitAgentWalletRequestResponse,
    SubmitPolicyChangeInput, SubmitPolicyChangeResponse, SubmitTxFinalityCallbackInput,
    SubmitTxHashCallbackInput, SubmitX402PaymentRequestInput, SubmitX402PaymentResultInput,
    UpdatePolicyLifecycleInput, X402PaymentFailureSource, X402PaymentResult,
};
use crate::api::pagination::{resolve_pagination, DEFAULT_PAGE_LIMIT};
#[cfg(not(test))]
use crate::config::SigningBackend;
use crate::config::{RuntimeConfig, RuntimeConfigInput};
use crate::domain::agent::{
    build_invite_secret, build_signup_invite_code, hash_invite_secret, hash_signup_invite_code,
    verify_invite_secret, AgentInvite, AgentRecord, AgentWallet, HumanUser, InviteStatus,
    SignupInviteStatus, UserSignupInvite,
};
use crate::domain::approval::ApprovalDecision;
use crate::domain::audit::{AuditEvent, AuditEventType, ReasonCode};
use crate::domain::execution::{
    build_eip1559_transaction, encode_eip1559_signing_payload, encode_signed_eip1559_raw_tx,
    estimated_max_fee_cost, extract_tx_context, hash_message_sha256, hex_encode, is_valid_tx_hash,
    keccak256_hash, parse_execution_envelope, tx_context_with_envelope, tx_hash_hex,
    validate_preflight, BuildSignedEvmTransactionResponse, SignedEvmTransaction, TxFinalityStatus,
};
use crate::domain::policy::{
    evaluate_policy_specs, ChainType, PolicyChangeRequestRecord, PolicyChangeStatus,
    PolicyDecision, PolicyEvalContext, PolicyExplain, PolicyHead, PolicyLifecycleStatus,
    PolicyVersionRecord, SpendWindowAggregate, WalletPolicyBinding,
};
use crate::domain::request::{
    AgentWalletRequest, EvmIntent, RequestIntent, RequestStatus, X402PaymentContext,
    X402RetryArtifacts,
};
use crate::domain::x402::{
    build_payment_canonical_payload, build_payment_header, parse_payment_required,
    select_exact_route, validate_facilitator_support, X402AcceptedRoute,
};
use crate::service::guards::{
    ensure_active_agent_with_audit, ensure_active_wallet_submitter, ensure_controller,
    ensure_policy_owner, ensure_policy_owner_or_delegated_agent, ensure_wallet_owner,
    ensure_wallet_owner_or_active_bound_agent, facilitator_urls_match, validate_field_size,
    validate_x402_field_size, PolicyCreatorAuth,
};
use crate::state::store;

pub mod api;
pub mod config;
pub mod domain;
pub mod service;
pub mod state;

#[ic_cdk::init]
fn init(args: InitArgs) {
    if let Err(error) = initialize_runtime(args) {
        ic_cdk::trap(&error);
    }
}

#[ic_cdk::post_upgrade]
fn post_upgrade(config: Option<RuntimeConfigInput>) {
    if let Err(error) = post_upgrade_runtime(config) {
        ic_cdk::trap(&error);
    }
}

fn post_upgrade_runtime(config: Option<RuntimeConfigInput>) -> Result<(), String> {
    store::ensure_schema_version()?;
    if let Some(config) = config {
        let runtime_config = RuntimeConfig::from_input(Some(config))?;
        store::set_runtime_config(runtime_config);
    }
    Ok(())
}

fn initialize_runtime(args: InitArgs) -> Result<(), String> {
    store::ensure_schema_version()?;
    let runtime_config = RuntimeConfig::from_input(args.config)?;
    store::set_runtime_config(runtime_config);
    Ok(())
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
async fn build_signed_evm_transaction(
    input: BuildSignedEvmTransactionInput,
) -> ApiResult<BuildSignedEvmTransactionResponse> {
    build_signed_evm_transaction_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
        .await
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
async fn register_user(input: RegisterUserInput) -> ApiResult<RegisterUserResponse> {
    register_user_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input).await
}

#[ic_cdk::query]
fn get_my_user() -> ApiResult<GetMyUserResponse> {
    get_my_user_internal(ic_cdk::api::msg_caller())
}

#[ic_cdk::query]
fn get_signup_policy() -> SignupPolicyResponse {
    get_signup_policy_internal()
}

#[ic_cdk::update]
async fn create_wallet(input: CreateWalletInput) -> ApiResult<CreateWalletResponse> {
    create_wallet_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input).await
}

#[ic_cdk::query]
fn list_my_wallets(pagination: Option<PaginationInput>) -> ListWalletsResponse {
    list_my_wallets_internal(ic_cdk::api::msg_caller(), pagination)
}

#[ic_cdk::query]
fn get_wallet(wallet_id: String) -> ApiResult<GetWalletResponse> {
    get_wallet_internal(ic_cdk::api::msg_caller(), wallet_id)
}

#[ic_cdk::query]
fn list_wallet_requests(
    wallet_id: String,
    pagination: Option<PaginationInput>,
) -> ApiResult<ListWalletRequestsResponse> {
    list_wallet_requests_internal(ic_cdk::api::msg_caller(), wallet_id, pagination)
}

#[ic_cdk::update]
async fn create_user_signup_invite_code(
    input: CreateUserSignupInviteCodeInput,
) -> ApiResult<CreateUserSignupInviteCodeResponse> {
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
                format!("failed to generate signup invite code: {error:?}"),
            )
        })?;

    create_user_signup_invite_code_internal(caller, timestamp_ns, true, input, random_seed)
}

#[ic_cdk::update]
fn revoke_user_signup_invite_code(invite_id: String) -> ApiResult<SignupInviteStatus> {
    revoke_user_signup_invite_code_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        invite_id,
    )
}

#[ic_cdk::query]
fn list_user_signup_invite_codes(
    status: Option<SignupInviteStatus>,
    pagination: Option<PaginationInput>,
) -> ApiResult<ListUserSignupInviteCodesResponse> {
    list_user_signup_invite_codes_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        is_caller_controller(ic_cdk::api::msg_caller()),
        status,
        pagination,
    )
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
    let is_controller = is_caller_controller(caller);

    let random_seed = ic_cdk::management_canister::raw_rand()
        .await
        .map_err(|error| {
            ApiError::new(
                ReasonCode::INVITE_SECRET_GENERATION_FAILED,
                format!("failed to generate invite secret: {error:?}"),
            )
        })?;

    create_agent_invite_internal(caller, timestamp_ns, is_controller, input, random_seed)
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
fn set_wallet_policy_binding(input: SetWalletPolicyBindingInput) -> ApiResult<WalletPolicyBinding> {
    set_wallet_policy_binding_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::query]
fn get_request(
    request_id: String,
    pagination: Option<PaginationInput>,
) -> ApiResult<GetRequestResponse> {
    get_request_internal(ic_cdk::api::msg_caller(), request_id, pagination)
}

#[ic_cdk::query]
fn list_pending_approvals(pagination: Option<PaginationInput>) -> ListPendingApprovalsResponse {
    list_pending_approvals_internal(ic_cdk::api::msg_caller(), pagination)
}

#[ic_cdk::query]
fn get_wallet_policy_binding(wallet_id: String) -> ApiResult<WalletPolicyBinding> {
    get_wallet_policy_binding_internal(ic_cdk::api::msg_caller(), wallet_id)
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
fn get_invite(invite_id: String) -> ApiResult<GetInviteResponse> {
    get_invite_internal(ic_cdk::api::time(), invite_id)
}

#[ic_cdk::query]
fn list_pending_invites(pagination: Option<PaginationInput>) -> ListInvitesResponse {
    list_pending_invites_internal(ic_cdk::api::time(), pagination)
}

#[ic_cdk::query]
fn list_my_agent_invites(
    status: Option<InviteStatus>,
    pagination: Option<PaginationInput>,
) -> ApiResult<ListInvitesResponse> {
    list_my_agent_invites_internal(
        ic_cdk::api::msg_caller(),
        ic_cdk::api::time(),
        status,
        pagination,
    )
}

struct RequestCreationInput {
    caller: Principal,
    timestamp_ns: u64,
    wallet: AgentWallet,
    intent: RequestIntent,
    explanation: String,
    dedup_key: Option<String>,
    x402_payment: Option<X402PaymentContext>,
}

fn create_request_with_policy(
    input: RequestCreationInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    let runtime_config = store::runtime_config();
    let RequestCreationInput {
        caller,
        timestamp_ns,
        wallet,
        intent,
        explanation,
        dedup_key,
        x402_payment,
    } = input;
    let is_x402_request = x402_payment.is_some();
    let wallet_agent_principal = wallet.agent_principal.ok_or_else(|| {
        ApiError::new(
            ReasonCode::WALLET_AGENT_NOT_LINKED,
            format!("wallet {} has no linked agent principal", wallet.wallet_id),
        )
    })?;
    let wallet_id = wallet.wallet_id;

    if let Some(dedup_key_value) = dedup_key.as_ref() {
        if let Some(existing_request_id) =
            store::find_request_by_dedup_key(&wallet_id, dedup_key_value, timestamp_ns)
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

    store::enforce_wallet_rate_limit(
        &wallet_id,
        timestamp_ns,
        runtime_config.max_requests_per_minute_per_agent,
        runtime_config.max_active_requests_per_agent,
        true,
    )?;

    let _agent = store::get_agent_by_principal(&wallet_agent_principal).ok_or_else(|| {
        ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent not found for wallet {wallet_id}"),
        )
    })?;
    let tx_ctx = extract_tx_context(&intent)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let policy_explain = if let Some(binding) = store::get_wallet_policy_binding(&wallet_id) {
        if binding.policy_ids.is_empty() {
            default_owner_approval_policy_explain()
        } else {
            let loaded_specs = store::load_active_policy_specs(&binding.policy_ids, ChainType::Evm)
                .map_err(map_policy_load_error)?;
            let specs = loaded_specs
                .iter()
                .map(|(policy_id, spec)| (policy_id.clone(), spec))
                .collect::<Vec<_>>();
            evaluate_policy_specs(
                &intent.method,
                &specs,
                &PolicyEvalContext {
                    tx: &tx_ctx,
                    x402: x402_payment.as_ref(),
                },
            )
        }
    } else {
        default_owner_approval_policy_explain()
    };
    let policy_decision = policy_explain.decision.clone();

    let request_id = store::next_request_id();
    let request = AgentWalletRequest {
        id: request_id.clone(),
        wallet_id: wallet_id.clone(),
        submitted_by: caller,
        agent_principal: wallet_agent_principal,
        intent,
        explanation,
        dedup_key: dedup_key.clone(),
        status: RequestStatus::Created,
        policy_decision: policy_decision.clone(),
        policy_explain: policy_explain.clone(),
        signed_tx: None,
        tx_hash: None,
        terminal_block_number: None,
        terminal_reason: None,
        spend_hold_released_at_ns: None,
        x402_payment,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };

    store::insert_request(request);
    if let Some(dedup_key_value) = dedup_key {
        store::insert_dedup_key(&wallet_id, &dedup_key_value, &request_id, timestamp_ns);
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

    if is_x402_request && policy_decision != PolicyDecision::Deny {
        store::append_audit_event(AuditEvent {
            request_id: request_id.clone(),
            event_type: AuditEventType::ExecutionMetadataUpdated,
            from_status: Some(final_status.clone()),
            to_status: Some(final_status.clone()),
            reason_code: ReasonCode::X402_POLICY_ALLOW.to_string(),
            actor: caller,
            timestamp_ns,
        });
    }

    Ok(SubmitAgentWalletRequestResponse {
        request_id,
        status: final_status,
        policy_decision,
        policy_explain,
    })
}

pub(crate) fn submit_agent_wallet_request_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitAgentWalletRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    let runtime_config = store::runtime_config();

    let SubmitAgentWalletRequestInput {
        wallet_id,
        intent,
        explanation,
        dedup_key,
    } = input;
    validate_field_size(
        "wallet_id",
        &wallet_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    let wallet = ensure_active_wallet_submitter(caller, &wallet_id)?;

    validate_field_size(
        "explanation",
        &explanation,
        runtime_config.max_explanation_bytes as usize,
    )?;
    if let Some(dedup_key_value) = dedup_key.as_ref() {
        validate_field_size(
            "dedup_key",
            dedup_key_value,
            runtime_config.max_dedup_key_bytes as usize,
        )?;
    }
    create_request_with_policy(RequestCreationInput {
        caller,
        timestamp_ns,
        wallet,
        intent,
        explanation,
        dedup_key,
        x402_payment: None,
    })
}

pub(crate) fn submit_x402_payment_request_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitX402PaymentRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    let runtime_config = store::runtime_config();

    let SubmitX402PaymentRequestInput {
        wallet_id,
        resource_origin,
        payment_required_header,
        facilitator_url,
        explanation,
        dedup_key,
    } = input;
    validate_field_size(
        "wallet_id",
        &wallet_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    let wallet = ensure_active_wallet_submitter(caller, &wallet_id)?;

    validate_field_size(
        "resource_origin",
        &resource_origin,
        runtime_config.max_callback_failure_reason_bytes as usize,
    )?;
    validate_field_size(
        "facilitator_url",
        &facilitator_url,
        runtime_config.max_callback_failure_reason_bytes as usize,
    )?;
    validate_field_size(
        "explanation",
        &explanation,
        runtime_config.max_explanation_bytes as usize,
    )?;
    if let Some(dedup_key_value) = dedup_key.as_ref() {
        validate_field_size(
            "dedup_key",
            dedup_key_value,
            runtime_config.max_dedup_key_bytes as usize,
        )?;
    }

    validate_x402_field_size(
        "payment_required_header",
        &payment_required_header,
        runtime_config.max_x402_payment_required_header_bytes as usize,
    )?;

    let requirement = parse_payment_required(&payment_required_header)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let selected_route = select_exact_route(&requirement, &runtime_config.allowed_x402_networks)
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
    let x402_context = X402PaymentContext {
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
    };

    create_request_with_policy(RequestCreationInput {
        caller,
        timestamp_ns,
        wallet,
        intent,
        explanation,
        dedup_key,
        x402_payment: Some(x402_context),
    })
}

pub(crate) async fn build_x402_payment_header_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: BuildX402PaymentHeaderInput,
) -> ApiResult<BuildX402PaymentHeaderResponse> {
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &input.request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "facilitator_url",
        &input.facilitator_url,
        runtime_config.max_callback_failure_reason_bytes as usize,
    )?;
    let Some(request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    ensure_request_actor_with_audit(
        caller,
        &request,
        &input.request_id,
        ReasonCode::UNAUTHORIZED_SIGNER,
        "caller is not authorized to build x402 header",
        timestamp_ns,
    )?;

    ensure_active_agent_with_audit(
        request.agent_principal,
        caller,
        &input.request_id,
        &request.status,
        timestamp_ns,
    )?;

    let Some(x402_context) = request.x402_payment.clone() else {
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

    if let Err(error) = store::enforce_wallet_rate_limit(
        &request.wallet_id,
        timestamp_ns,
        runtime_config.max_requests_per_minute_per_agent,
        runtime_config.max_active_requests_per_agent,
        false,
    ) {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::TransitionRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: error.reason_code.clone(),
            actor: caller,
            timestamp_ns,
        });
        return Err(error);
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

    validate_x402_field_size(
        "nonce",
        &input.nonce,
        runtime_config.max_x402_nonce_bytes as usize,
    )?;
    if store::has_x402_nonce(&request.wallet_id, &input.nonce, timestamp_ns) {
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

    let _ = &input.supported_capabilities;
    let trusted_capabilities = runtime_config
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
    let wallet_id = resolve_wallet_signing_wallet_id_for_request(&request, &input.request_id)?;
    let signature = sign_message_hash_for_wallet(&wallet_id, &message_hash).await?;
    let payment_header = build_payment_header(&hex_encode(&signature));
    validate_x402_field_size(
        "payment_header",
        &payment_header,
        runtime_config.max_x402_payment_header_bytes as usize,
    )?;
    let (status, payment_header) = persist_x402_header_if_still_approved(
        &input.request_id,
        caller,
        timestamp_ns,
        &input.nonce,
        payment_header,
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
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &input.request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "submission_id",
        &input.submission_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    if let Some(payment_response) = input.payment_response.as_ref() {
        validate_x402_field_size(
            "payment_response",
            payment_response,
            runtime_config.max_x402_payment_response_bytes as usize,
        )?;
    }
    if let Some(failure_detail) = input.failure_detail.as_ref() {
        validate_x402_field_size(
            "failure_detail",
            failure_detail,
            runtime_config.max_x402_failure_detail_bytes as usize,
        )?;
    }

    let Some(request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    ensure_request_actor_with_audit(
        caller,
        &request,
        &input.request_id,
        ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
        "caller is not authorized to submit x402 result",
        timestamp_ns,
    )?;

    ensure_active_agent_with_audit(
        request.agent_principal,
        caller,
        &input.request_id,
        &request.status,
        timestamp_ns,
    )?;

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
        &request.wallet_id,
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
        &request.wallet_id,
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
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    let Some(request) = store::get_request(&request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };
    let current_status = request.status.clone();

    let Some(wallet_owner) = store::get_wallet_owner(&request.wallet_id) else {
        store::append_audit_event(AuditEvent {
            request_id: request_id.clone(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(current_status.clone()),
            to_status: Some(current_status.clone()),
            reason_code: ReasonCode::WALLET_NOT_FOUND.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::WALLET_NOT_FOUND,
            format!(
                "wallet {} not found for request {request_id}",
                request.wallet_id
            ),
        ));
    };

    if caller != wallet_owner {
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
            "caller is not the wallet owner approver",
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
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &input.request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    if let Some(reason) = input.reason.as_ref() {
        validate_field_size(
            "reason",
            reason,
            runtime_config.max_callback_failure_reason_bytes as usize,
        )?;
    }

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

pub(crate) async fn build_signed_evm_transaction_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: BuildSignedEvmTransactionInput,
) -> ApiResult<BuildSignedEvmTransactionResponse> {
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &input.request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "nonce",
        &input.nonce,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "gas_limit",
        &input.gas_limit,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "max_fee_per_gas",
        &input.max_fee_per_gas,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "max_priority_fee_per_gas",
        &input.max_priority_fee_per_gas,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    let Some(request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    ensure_request_actor_with_audit(
        caller,
        &request,
        &input.request_id,
        ReasonCode::UNAUTHORIZED_SIGNER,
        "caller is not authorized to build signed evm transaction",
        timestamp_ns,
    )?;

    ensure_active_agent_with_audit(
        request.agent_principal,
        caller,
        &input.request_id,
        &request.status,
        timestamp_ns,
    )?;

    if request.x402_payment.is_some() {
        let reason_code =
            ReasonCode::invalid_transition(&request.status, &RequestStatus::Processing);
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::TransitionRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: reason_code.clone(),
            actor: caller,
            timestamp_ns,
        });
        return Err(ApiError::new(
            reason_code,
            "x402 requests must use x402 payment header flow",
        ));
    }

    if request.status == RequestStatus::Processing {
        let Some(signed_tx) = request.signed_tx.clone() else {
            return Err(ApiError::new(
                ReasonCode::invalid_transition(
                    &RequestStatus::Processing,
                    &RequestStatus::Processing,
                ),
                "signed transaction missing for processing request",
            ));
        };

        return Ok(BuildSignedEvmTransactionResponse {
            request_id: input.request_id,
            status: RequestStatus::Processing,
            signed_tx,
        });
    }

    if request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&request.status, &RequestStatus::Processing),
            "request is not ready for signing",
        ));
    }

    if let Err(error) = store::enforce_wallet_rate_limit(
        &request.wallet_id,
        timestamp_ns,
        runtime_config.max_requests_per_minute_per_agent,
        runtime_config.max_active_requests_per_agent,
        false,
    ) {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::TransitionRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: error.reason_code.clone(),
            actor: caller,
            timestamp_ns,
        });
        return Err(error);
    }

    let envelope = parse_execution_envelope(
        &input.nonce,
        &input.gas_limit,
        &input.max_fee_per_gas,
        &input.max_priority_fee_per_gas,
    )
    .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    enforce_execution_envelope_caps(&envelope, &runtime_config)?;

    if let Err(error) = validate_preflight(&request.intent) {
        let _ = transition_request(
            &input.request_id,
            RequestStatus::Failed,
            caller,
            timestamp_ns,
            error.reason_code.clone(),
        );
        return Err(ApiError::new(error.reason_code, error.message));
    }

    let tx_context = tx_context_with_envelope(
        extract_tx_context(&request.intent)
            .map_err(|error| ApiError::new(error.reason_code, error.message))?,
        &envelope,
    )
    .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let execution_policy = evaluate_request_execution_policy(&request, &tx_context)?;
    if execution_policy.decision == PolicyDecision::Deny {
        store::append_audit_event(AuditEvent {
            request_id: input.request_id.clone(),
            event_type: AuditEventType::TransitionRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: execution_policy.reason_code.clone(),
            actor: caller,
            timestamp_ns,
        });
        return Err(ApiError::new(
            execution_policy.reason_code,
            "execution denied by policy",
        ));
    }

    let tx = build_eip1559_transaction(&request.intent, &envelope)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let signing_payload = encode_eip1559_signing_payload(&tx);
    let signing_hash = keccak256_hash(&signing_payload);
    let wallet_id = resolve_wallet_signing_wallet_id_for_request(&request, &input.request_id)?;
    let signature = sign_message_hash_for_wallet(&wallet_id, &signing_hash).await?;
    let wallet = store::get_wallet(&request.wallet_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::WALLET_NOT_FOUND,
            format!("wallet {} not found", request.wallet_id),
        )
    })?;
    let (y_parity, r, s) =
        recover_signature_components(&signing_payload, &signature, &wallet.evm_address)?;
    let raw_tx_bytes = encode_signed_eip1559_raw_tx(&tx, y_parity, &r, &s);
    let signed_tx = SignedEvmTransaction {
        raw_tx_hex: format!("0x{}", hex_encode(&raw_tx_bytes)),
        tx_hash: tx_hash_hex(&raw_tx_bytes),
        from: wallet.evm_address,
        chain_id: tx.chain_id,
        nonce: tx.nonce.to_string(),
        gas_limit: tx.gas_limit.to_string(),
        max_fee_per_gas: tx.max_fee_per_gas.to_string(),
        max_priority_fee_per_gas: tx.max_priority_fee_per_gas.to_string(),
    };
    let (status, signed_tx) = persist_signed_evm_transaction_if_still_approved(
        &input.request_id,
        caller,
        timestamp_ns,
        signed_tx,
    )?;

    Ok(BuildSignedEvmTransactionResponse {
        request_id: input.request_id,
        status,
        signed_tx,
    })
}

fn enforce_execution_envelope_caps(
    envelope: &crate::domain::execution::EvmExecutionEnvelope,
    runtime_config: &RuntimeConfig,
) -> ApiResult<()> {
    if envelope.gas_limit > runtime_config.max_gas_limit {
        return Err(ApiError::new(
            ReasonCode::EXECUTION_FEE_CAP_EXCEEDED,
            "gas_limit exceeds configured maximum",
        ));
    }
    if envelope.max_fee_per_gas > runtime_config.max_max_fee_per_gas {
        return Err(ApiError::new(
            ReasonCode::EXECUTION_FEE_CAP_EXCEEDED,
            "max_fee_per_gas exceeds configured maximum",
        ));
    }
    if envelope.max_priority_fee_per_gas > runtime_config.max_max_priority_fee_per_gas {
        return Err(ApiError::new(
            ReasonCode::EXECUTION_FEE_CAP_EXCEEDED,
            "max_priority_fee_per_gas exceeds configured maximum",
        ));
    }
    let estimated_cost = estimated_max_fee_cost(envelope)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    if estimated_cost > runtime_config.max_estimated_fee_cost {
        return Err(ApiError::new(
            ReasonCode::EXECUTION_FEE_CAP_EXCEEDED,
            "estimated max fee cost exceeds configured maximum",
        ));
    }

    Ok(())
}

fn evaluate_request_execution_policy(
    request: &AgentWalletRequest,
    tx_context: &crate::domain::execution::TxContext,
) -> ApiResult<PolicyExplain> {
    let Some(binding) = store::get_wallet_policy_binding(&request.wallet_id) else {
        return Ok(default_owner_approval_policy_explain());
    };

    if binding.policy_ids.is_empty() {
        return Ok(default_owner_approval_policy_explain());
    }

    let loaded_specs = store::load_active_policy_specs(&binding.policy_ids, ChainType::Evm)
        .map_err(map_policy_load_error)?;
    let specs = loaded_specs
        .iter()
        .map(|(policy_id, spec)| (policy_id.clone(), spec))
        .collect::<Vec<_>>();
    Ok(evaluate_policy_specs(
        &request.intent.method,
        &specs,
        &PolicyEvalContext {
            tx: tx_context,
            x402: None,
        },
    ))
}

fn recover_signature_components(
    signing_payload: &[u8],
    signature_bytes: &[u8],
    expected_from: &str,
) -> ApiResult<(u8, [u8; 32], [u8; 32])> {
    #[cfg(test)]
    {
        let _ = signing_payload;
        let _ = expected_from;
        let signature = Signature::try_from(signature_bytes).map_err(|_| {
            ApiError::new(
                ReasonCode::EXECUTION_SIGNING_FAILED,
                "signature must be 64-byte secp256k1 r||s",
            )
        })?;
        let normalized = signature.normalize_s().unwrap_or(signature);
        let normalized_bytes = normalized.to_bytes();
        let mut r = [0u8; 32];
        let mut s = [0u8; 32];
        r.copy_from_slice(&normalized_bytes[..32]);
        s.copy_from_slice(&normalized_bytes[32..]);
        Ok((0, r, s))
    }

    #[cfg(not(test))]
    {
        let signature = Signature::try_from(signature_bytes).map_err(|_| {
            ApiError::new(
                ReasonCode::EXECUTION_SIGNING_FAILED,
                "signature must be 64-byte secp256k1 r||s",
            )
        })?;
        let normalized = signature.normalize_s().unwrap_or(signature);
        let normalized_bytes = normalized.to_bytes();

        for parity in [0u8, 1u8] {
            let Some(recovery_id) = RecoveryId::from_byte(parity) else {
                continue;
            };
            let digest = Keccak256::new_with_prefix(signing_payload);
            let Ok(verifying_key) =
                VerifyingKey::recover_from_digest(digest, &normalized, recovery_id)
            else {
                continue;
            };
            let encoded = verifying_key.to_encoded_point(false);
            let recovered =
                ethereum_address_from_uncompressed_pubkey(encoded.as_bytes()).map_err(|error| {
                    ApiError::new(ReasonCode::EXECUTION_SIGNING_FAILED, error.message)
                })?;
            if recovered == expected_from {
                let mut r = [0u8; 32];
                let mut s = [0u8; 32];
                r.copy_from_slice(&normalized_bytes[..32]);
                s.copy_from_slice(&normalized_bytes[32..]);
                return Ok((parity, r, s));
            }
        }

        Err(ApiError::new(
            ReasonCode::EXECUTION_SIGNING_FAILED,
            "failed to recover y_parity for signature",
        ))
    }
}

fn persist_signed_evm_transaction_if_still_approved(
    request_id: &str,
    caller: Principal,
    timestamp_ns: u64,
    signed_tx: SignedEvmTransaction,
) -> ApiResult<(RequestStatus, SignedEvmTransaction)> {
    let Some(mut latest_request) = store::get_request(request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    if latest_request.status == RequestStatus::Processing {
        if let Some(existing_tx) = latest_request.signed_tx.clone() {
            return Ok((RequestStatus::Processing, existing_tx));
        }

        return Err(ApiError::new(
            ReasonCode::invalid_transition(&RequestStatus::Processing, &RequestStatus::Processing),
            "signed transaction missing for processing request",
        ));
    }

    if latest_request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(&latest_request.status, &RequestStatus::Processing),
            "request is no longer ready for signing",
        ));
    }

    latest_request.signed_tx = Some(signed_tx.clone());
    latest_request.updated_at_ns = timestamp_ns;
    store::update_request(latest_request);

    let status = transition_request(
        request_id,
        RequestStatus::Processing,
        caller,
        timestamp_ns,
        ReasonCode::SIGNED_EVM_TRANSACTION_BUILT.to_string(),
    )?;

    Ok((status, signed_tx))
}

fn persist_x402_header_if_still_approved(
    request_id: &str,
    actor: Principal,
    timestamp_ns: u64,
    nonce: &str,
    payment_header: String,
) -> ApiResult<(RequestStatus, String)> {
    let Some(mut latest_request) = store::get_request(request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    let Some(mut latest_x402_context) = latest_request.x402_payment.clone() else {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &latest_request.status,
                &RequestStatus::SignedPaymentPayload,
            ),
            "request is not an x402 request",
        ));
    };

    if latest_request.status == RequestStatus::SignedPaymentPayload {
        if let Some(existing_header) = latest_x402_context.retry_artifacts.payment_header {
            return Ok((RequestStatus::SignedPaymentPayload, existing_header));
        }

        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &RequestStatus::SignedPaymentPayload,
                &RequestStatus::SignedPaymentPayload,
            ),
            "x402 payment header missing",
        ));
    }

    if latest_request.status != RequestStatus::Approved {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &latest_request.status,
                &RequestStatus::SignedPaymentPayload,
            ),
            "request is no longer ready for x402 header building",
        ));
    }

    store::record_x402_nonce(&latest_request.wallet_id, nonce, request_id, timestamp_ns).map_err(
        |_| {
            ApiError::new(
                ReasonCode::X402_NONCE_REPLAY,
                "x402 nonce has already been used",
            )
        },
    )?;

    latest_x402_context.retry_artifacts.payment_header = Some(payment_header.clone());
    latest_request.x402_payment = Some(latest_x402_context);
    latest_request.updated_at_ns = timestamp_ns;
    store::update_request(latest_request);

    let status = transition_request(
        request_id,
        RequestStatus::SignedPaymentPayload,
        actor,
        timestamp_ns,
        ReasonCode::X402_PAYMENT_HEADER_BUILT.to_string(),
    )?;

    Ok((status, payment_header))
}

pub(crate) fn submit_tx_hash_callback_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitTxHashCallbackInput,
) -> ApiResult<RequestStatus> {
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &input.request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    let Some(mut request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    ensure_request_actor_with_audit(
        caller,
        &request,
        &input.request_id,
        ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
        "caller is not authorized to submit callbacks",
        timestamp_ns,
    )?;

    ensure_active_agent_with_audit(
        request.agent_principal,
        caller,
        &input.request_id,
        &request.status,
        timestamp_ns,
    )?;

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
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &input.request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    if let Some(reason) = input.reason.as_ref() {
        validate_field_size(
            "reason",
            reason,
            runtime_config.max_callback_failure_reason_bytes as usize,
        )?;
    }

    let Some(request) = store::get_request(&input.request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {} not found", input.request_id),
        ));
    };

    ensure_request_actor_with_audit(
        caller,
        &request,
        &input.request_id,
        ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
        "caller is not authorized to submit callbacks",
        timestamp_ns,
    )?;

    ensure_active_agent_with_audit(
        request.agent_principal,
        caller,
        &input.request_id,
        &request.status,
        timestamp_ns,
    )?;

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

pub(crate) fn get_request_internal(
    caller: Principal,
    request_id: String,
    pagination: Option<PaginationInput>,
) -> ApiResult<GetRequestResponse> {
    let runtime_config = store::runtime_config();
    validate_field_size(
        "request_id",
        &request_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    let Some(request) = store::get_request(&request_id) else {
        return Err(ApiError::new(
            ReasonCode::REQUEST_NOT_FOUND,
            format!("request {request_id} not found"),
        ));
    };

    if !is_caller_controller(caller) {
        ensure_wallet_owner_or_active_bound_agent(caller, &request.wallet_id)?;
    }

    let (audit_events, audit_events_total) =
        store::get_audit_events_paginated(&request_id, pagination.as_ref());

    Ok(GetRequestResponse {
        request,
        audit_events,
        audit_events_total,
    })
}

pub(crate) fn list_pending_approvals_internal(
    caller: Principal,
    pagination: Option<PaginationInput>,
) -> ListPendingApprovalsResponse {
    let owned_wallet_ids: std::collections::HashSet<String> = store::list_wallets_by_owner(&caller)
        .into_iter()
        .map(|wallet| wallet.wallet_id)
        .collect();

    let pending_ids = store::pending_approval_ids()
        .into_iter()
        .filter(|request_id| {
            store::get_request(request_id)
                .map(|request| owned_wallet_ids.contains(&request.wallet_id))
                .unwrap_or(false)
        })
        .collect::<Vec<_>>();

    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);

    let items = pending_ids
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
        total: pending_ids.len() as u64,
    }
}

pub(crate) fn create_policy_internal(
    caller: Principal,
    timestamp_ns: u64,
    _is_controller: bool,
    input: CreatePolicyInput,
) -> ApiResult<CreatePolicyResponse> {
    let creator_auth = ensure_policy_owner_or_delegated_agent(caller, input.owner_id)?;
    let created_by_delegated_agent = matches!(creator_auth, PolicyCreatorAuth::DelegatedAgent);

    let policy_id = store::next_policy_id();
    let head = PolicyHead {
        policy_id: policy_id.clone(),
        owner_id: input.owner_id,
        created_by: caller,
        created_by_delegated_agent,
        chain_type: input.chain_type,
        status: if created_by_delegated_agent {
            PolicyLifecycleStatus::Inactive
        } else {
            PolicyLifecycleStatus::Active
        },
        active_version: 1,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };
    let version = PolicyVersionRecord {
        policy_id,
        version: 1,
        spec: input.spec,
        created_by: caller,
        created_by_delegated_agent,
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
    let runtime_config = store::runtime_config();
    validate_field_size(
        "policy_id",
        &input.policy_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "explanation",
        &input.explanation,
        runtime_config.max_explanation_bytes as usize,
    )?;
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
    validate_client_provided_id("change_id", &change_id)?;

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

    if caller != head.owner_id {
        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_APPROVER,
            "caller is not the policy owner approver",
        ));
    }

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
                created_by_delegated_agent: false,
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

fn validate_policy_ids_for_binding(policy_ids: &[String]) -> ApiResult<()> {
    if policy_ids.is_empty() {
        return Err(ApiError::new(
            "empty_policy_binding",
            "policy_ids cannot be empty",
        ));
    }

    for policy_id in policy_ids {
        validate_client_provided_id("policy_id", policy_id)?;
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

    Ok(())
}

fn validate_policy_ids_for_wallet_binding(
    wallet_owner: Principal,
    policy_ids: &[String],
) -> ApiResult<()> {
    validate_policy_ids_for_binding(policy_ids)?;
    for policy_id in policy_ids {
        let Some(head) = store::get_policy_head(policy_id) else {
            return Err(ApiError::new(
                ReasonCode::policy_not_found(policy_id),
                format!("policy {policy_id} not found"),
            ));
        };
        if head.owner_id != wallet_owner {
            return Err(ApiError::new(
                "unauthorized_policy_owner",
                format!("policy {policy_id} owner does not match wallet owner"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn set_wallet_policy_binding_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SetWalletPolicyBindingInput,
) -> ApiResult<WalletPolicyBinding> {
    validate_client_provided_id("wallet_id", &input.wallet_id)?;
    let wallet = ensure_wallet_owner(caller, &input.wallet_id)?;
    validate_policy_ids_for_wallet_binding(wallet.owner_principal, &input.policy_ids)?;

    let binding = WalletPolicyBinding {
        wallet_id: input.wallet_id,
        policy_ids: input.policy_ids,
        updated_at_ns: timestamp_ns,
    };

    store::set_wallet_policy_binding(binding.clone());
    Ok(binding)
}

pub(crate) fn get_wallet_policy_binding_internal(
    caller: Principal,
    wallet_id: String,
) -> ApiResult<WalletPolicyBinding> {
    validate_client_provided_id("wallet_id", &wallet_id)?;
    ensure_wallet_owner_or_active_bound_agent(caller, &wallet_id)?;
    store::get_wallet_policy_binding(&wallet_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::policy_binding_not_found(&wallet_id),
            format!("policy binding not found for wallet {wallet_id}"),
        )
    })
}

pub(crate) fn get_policy_internal(policy_id: String) -> ApiResult<PolicyHead> {
    validate_client_provided_id("policy_id", &policy_id)?;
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
    validate_client_provided_id("policy_id", &policy_id)?;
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
    validate_client_provided_id("policy_id", &input.policy_id)?;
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
    validate_client_provided_id("policy_id", &input.policy_id)?;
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

    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);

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

    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);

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
    if validate_client_provided_id("policy_id", &policy_id).is_err() {
        return ListPolicyVersionsResponse {
            items: vec![],
            total: 0,
        };
    }
    let all_versions = store::list_policy_versions(&policy_id);
    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);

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

    Ok(evaluate_policy_specs(
        &input.method,
        &specs,
        &PolicyEvalContext {
            tx: &tx_ctx,
            x402: None,
        },
    ))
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

fn default_owner_approval_policy_explain() -> PolicyExplain {
    PolicyExplain {
        decision: PolicyDecision::Escalate,
        matched_rules: vec![],
        failed_conditions: vec![],
        reason_code: ReasonCode::POLICY_DEFAULT_OWNER_APPROVAL.to_string(),
        evaluated_policies: vec![],
    }
}

fn ensure_request_actor_with_audit(
    caller: Principal,
    request: &AgentWalletRequest,
    request_id: &str,
    reason_code: &'static str,
    message: &'static str,
    timestamp_ns: u64,
) -> ApiResult<()> {
    let Some(wallet) = store::get_wallet(&request.wallet_id) else {
        store::append_audit_event(AuditEvent {
            request_id: request_id.to_string(),
            event_type: AuditEventType::AuthorizationRejected,
            from_status: Some(request.status.clone()),
            to_status: Some(request.status.clone()),
            reason_code: ReasonCode::WALLET_NOT_FOUND.to_string(),
            actor: caller,
            timestamp_ns,
        });

        return Err(ApiError::new(
            ReasonCode::WALLET_NOT_FOUND,
            format!(
                "wallet {} not found for request {request_id}",
                request.wallet_id
            ),
        ));
    };

    if caller == wallet.owner_principal
        || (wallet.agent_principal == Some(caller) && request.agent_principal == caller)
    {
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

fn ensure_non_anonymous_principal(principal: Principal, field: &str) -> ApiResult<()> {
    if principal != Principal::anonymous() {
        return Ok(());
    }

    Err(ApiError::new(
        ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED,
        format!("{field} cannot be anonymous principal"),
    ))
}

fn validate_client_provided_id(field: &str, value: &str) -> ApiResult<()> {
    let runtime_config = store::runtime_config();
    validate_field_size(
        field,
        value,
        runtime_config.max_client_provided_id_bytes as usize,
    )
}

fn wallet_derivation_path(wallet_id: &str) -> Vec<Vec<u8>> {
    vec![b"agent-wallet".to_vec(), wallet_id.as_bytes().to_vec()]
}

fn resolve_wallet_signing_wallet_id_for_request(
    request: &AgentWalletRequest,
    request_id: &str,
) -> ApiResult<String> {
    let Some(wallet) = store::get_wallet(&request.wallet_id) else {
        return Err(ApiError::new(
            ReasonCode::WALLET_NOT_FOUND,
            format!(
                "wallet {} not found for request {request_id}",
                request.wallet_id
            ),
        ));
    };

    if wallet.agent_principal != Some(request.agent_principal) {
        return Err(ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!(
                "wallet {} agent principal mismatch for request {request_id}",
                request.wallet_id
            ),
        ));
    }

    Ok(wallet.wallet_id)
}

fn ethereum_address_from_uncompressed_pubkey(uncompressed_pubkey: &[u8]) -> ApiResult<String> {
    if uncompressed_pubkey.len() != 65 || uncompressed_pubkey.first().copied() != Some(0x04) {
        return Err(ApiError::new(
            ReasonCode::SIGNING_FAILED,
            "invalid secp256k1 uncompressed public key",
        ));
    }

    let digest = Keccak256::digest(&uncompressed_pubkey[1..]);
    Ok(format!("0x{}", hex_encode(&digest[12..])))
}

fn ethereum_address_from_sec1_pubkey(public_key: &[u8]) -> ApiResult<String> {
    let parsed = k256::PublicKey::from_sec1_bytes(public_key).map_err(|_| {
        ApiError::new(
            ReasonCode::SIGNING_FAILED,
            "invalid secp256k1 SEC1 public key",
        )
    })?;
    let uncompressed = parsed.to_encoded_point(false);
    ethereum_address_from_uncompressed_pubkey(uncompressed.as_bytes())
}

#[cfg(not(test))]
async fn fetch_ecdsa_public_key(
    runtime_config: &RuntimeConfig,
    derivation_path: Vec<Vec<u8>>,
) -> ApiResult<Vec<u8>> {
    let args = ic_cdk::management_canister::EcdsaPublicKeyArgs {
        canister_id: None,
        derivation_path,
        key_id: ic_cdk::management_canister::EcdsaKeyId {
            curve: ic_cdk::management_canister::EcdsaCurve::Secp256k1,
            name: runtime_config.ecdsa_key_name.clone(),
        },
    };

    match &runtime_config.signing_backend {
        SigningBackend::ManagementCanister => {
            let result = ic_cdk::management_canister::ecdsa_public_key(&args)
                .await
                .map_err(|error| {
                    ApiError::new(
                        ReasonCode::SIGNING_FAILED,
                        format!("failed to derive wallet address: {error:?}"),
                    )
                })?;
            Ok(result.public_key)
        }
        SigningBackend::ChainKeyTestingCanister { canister_id } => {
            let result: ic_cdk::management_canister::EcdsaPublicKeyResult =
                ic_cdk::call::Call::unbounded_wait(canister_id.to_owned(), "ecdsa_public_key")
                    .with_arg(&args)
                    .await
                    .map_err(|error| {
                        ApiError::new(
                            ReasonCode::SIGNING_FAILED,
                            format!(
                                "failed to derive wallet address via chain-key testing canister: {error:?}"
                            ),
                        )
                    })?
                    .candid()
                    .map_err(|error| {
                        ApiError::new(
                            ReasonCode::SIGNING_FAILED,
                            format!(
                                "failed to decode chain-key testing canister ecdsa_public_key response: {error:?}"
                            ),
                        )
                    })?;
            Ok(result.public_key)
        }
    }
}

#[cfg(not(test))]
async fn sign_with_ecdsa(
    runtime_config: &RuntimeConfig,
    derivation_path: Vec<Vec<u8>>,
    message_hash: &[u8; 32],
) -> ApiResult<Vec<u8>> {
    let args = ic_cdk::management_canister::SignWithEcdsaArgs {
        message_hash: message_hash.to_vec(),
        derivation_path,
        key_id: ic_cdk::management_canister::EcdsaKeyId {
            curve: ic_cdk::management_canister::EcdsaCurve::Secp256k1,
            name: runtime_config.ecdsa_key_name.clone(),
        },
    };

    match &runtime_config.signing_backend {
        SigningBackend::ManagementCanister => {
            let result = ic_cdk::management_canister::sign_with_ecdsa(&args)
                .await
                .map_err(|error| {
                    ApiError::new(
                        ReasonCode::SIGNING_FAILED,
                        format!("failed to sign message hash: {error:?}"),
                    )
                })?;
            Ok(result.signature)
        }
        SigningBackend::ChainKeyTestingCanister { canister_id } => {
            let result: ic_cdk::management_canister::SignWithEcdsaResult =
                ic_cdk::call::Call::unbounded_wait(canister_id.to_owned(), "sign_with_ecdsa")
                    .with_arg(&args)
                    .await
                    .map_err(|error| {
                        ApiError::new(
                            ReasonCode::SIGNING_FAILED,
                            format!(
                                "failed to sign message hash via chain-key testing canister: {error:?}"
                            ),
                        )
                    })?
                    .candid()
                    .map_err(|error| {
                        ApiError::new(
                            ReasonCode::SIGNING_FAILED,
                            format!(
                                "failed to decode chain-key testing canister sign_with_ecdsa response: {error:?}"
                            ),
                        )
                    })?;
            Ok(result.signature)
        }
    }
}

async fn derive_wallet_evm_address(wallet_id: &str) -> ApiResult<String> {
    #[cfg(not(test))]
    {
        let derivation_path = wallet_derivation_path(wallet_id);
        let runtime_config = store::runtime_config();
        let public_key = fetch_ecdsa_public_key(&runtime_config, derivation_path).await?;
        ethereum_address_from_sec1_pubkey(&public_key)
    }

    #[cfg(test)]
    {
        let derivation_path = wallet_derivation_path(wallet_id);
        let material = derivation_path
            .iter()
            .map(|component| hex_encode(component))
            .collect::<Vec<_>>()
            .join(":");
        let digest = keccak256_hash(material.as_bytes());
        Ok(format!("0x{}", hex_encode(&digest[12..])))
    }
}

async fn sign_message_hash_for_wallet(
    wallet_id: &str,
    message_hash: &[u8; 32],
) -> ApiResult<Vec<u8>> {
    #[cfg(not(test))]
    {
        let derivation_path = wallet_derivation_path(wallet_id);
        let runtime_config = store::runtime_config();
        let signature = sign_with_ecdsa(&runtime_config, derivation_path, message_hash).await?;
        Ok(signature)
    }

    #[cfg(test)]
    {
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(message_hash);
        signature[32..].copy_from_slice(message_hash);
        let _ = wallet_id;
        Ok(signature.to_vec())
    }
}

pub(crate) async fn register_user_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: RegisterUserInput,
) -> ApiResult<RegisterUserResponse> {
    ensure_non_anonymous_principal(caller, "caller")?;
    let runtime_config = store::runtime_config();

    if let Some(display_name) = input.display_name.as_ref() {
        validate_field_size(
            "display_name",
            display_name,
            runtime_config.max_agent_label_bytes as usize,
        )?;
    }

    if let Some(existing) = store::get_user_by_principal(&caller) {
        let default_wallet = ensure_default_wallet_for_user(caller, timestamp_ns).await?;
        return Ok(RegisterUserResponse {
            user: existing,
            default_wallet,
        });
    }

    if runtime_config.require_signup_invite_code {
        let Some(invite_code) = input.invite_code.as_ref() else {
            return Err(ApiError::new(
                ReasonCode::SIGNUP_INVITE_REQUIRED,
                "invite_code is required for registration",
            ));
        };
        validate_field_size(
            "invite_code",
            invite_code,
            runtime_config.max_callback_failure_reason_bytes as usize,
        )?;

        let invite_hash = hash_signup_invite_code(invite_code);
        let Some(mut invite) = refresh_user_signup_invite_by_hash(&invite_hash, timestamp_ns)
        else {
            return Err(ApiError::new(
                ReasonCode::SIGNUP_INVITE_NOT_FOUND,
                "signup invite code not found",
            ));
        };

        match invite.status {
            SignupInviteStatus::Pending => {}
            SignupInviteStatus::Claimed => {
                return Err(ApiError::new(
                    ReasonCode::SIGNUP_INVITE_ALREADY_CLAIMED,
                    "signup invite has already been claimed",
                ));
            }
            SignupInviteStatus::Revoked => {
                return Err(ApiError::new(
                    ReasonCode::SIGNUP_INVITE_REVOKED,
                    "signup invite has been revoked",
                ));
            }
            SignupInviteStatus::Expired => {
                return Err(ApiError::new(
                    ReasonCode::SIGNUP_INVITE_EXPIRED,
                    "signup invite has expired",
                ));
            }
        }

        let user = HumanUser {
            user_id: store::next_user_id(),
            principal: caller,
            display_name: input.display_name,
            created_at_ns: timestamp_ns,
            updated_at_ns: timestamp_ns,
        };
        store::insert_user(user.clone());

        invite
            .transition_to(SignupInviteStatus::Claimed, timestamp_ns)
            .map_err(|error| {
                ApiError::new(error.reason_code, "invalid signup invite transition")
            })?;
        invite.claimed_by = Some(caller);
        invite.claimed_at_ns = Some(timestamp_ns);
        store::update_user_signup_invite(invite);

        let default_wallet = ensure_default_wallet_for_user(caller, timestamp_ns).await?;
        return Ok(RegisterUserResponse {
            user,
            default_wallet,
        });
    }

    let user = HumanUser {
        user_id: store::next_user_id(),
        principal: caller,
        display_name: input.display_name,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };
    store::insert_user(user.clone());
    let default_wallet = ensure_default_wallet_for_user(caller, timestamp_ns).await?;
    Ok(RegisterUserResponse {
        user,
        default_wallet,
    })
}

pub(crate) fn get_my_user_internal(caller: Principal) -> ApiResult<GetMyUserResponse> {
    ensure_non_anonymous_principal(caller, "caller")?;
    let Some(user) = store::get_user_by_principal(&caller) else {
        return Err(ApiError::new(
            ReasonCode::USER_NOT_FOUND,
            format!("user not found for caller {caller}"),
        ));
    };

    Ok(GetMyUserResponse { user })
}

pub(crate) fn get_signup_policy_internal() -> SignupPolicyResponse {
    SignupPolicyResponse {
        require_signup_invite_code: store::runtime_config().require_signup_invite_code,
    }
}

async fn build_unlinked_wallet(
    owner_principal: Principal,
    label: String,
    metadata: Option<String>,
    timestamp_ns: u64,
) -> ApiResult<AgentWallet> {
    let wallet_id = store::next_wallet_id();
    let evm_address = derive_wallet_evm_address(&wallet_id).await?;

    Ok(AgentWallet {
        wallet_id,
        owner_principal,
        agent_principal: None,
        label,
        metadata,
        status: AgentStatus::Active,
        evm_address,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    })
}

fn default_wallet_label() -> String {
    "Default Wallet".to_string()
}

async fn ensure_default_wallet_for_user(
    caller: Principal,
    timestamp_ns: u64,
) -> ApiResult<AgentWallet> {
    let wallets = store::list_wallets_by_owner(&caller);
    if let Some(wallet) = wallets.into_iter().next() {
        return Ok(wallet);
    }

    let wallet = build_unlinked_wallet(caller, default_wallet_label(), None, timestamp_ns).await?;
    store::insert_wallet(wallet.clone());
    Ok(wallet)
}

pub(crate) async fn create_wallet_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: CreateWalletInput,
) -> ApiResult<CreateWalletResponse> {
    ensure_non_anonymous_principal(caller, "caller")?;
    let CreateWalletInput { label, metadata } = input;

    if !store::user_exists_for_principal(&caller) {
        return Err(ApiError::new(
            ReasonCode::USER_NOT_FOUND,
            format!("user not found for caller {caller}"),
        ));
    }

    let runtime_config = store::runtime_config();
    validate_field_size(
        "label",
        &label,
        runtime_config.max_agent_label_bytes as usize,
    )?;
    if let Some(metadata_value) = metadata.as_ref() {
        validate_field_size(
            "metadata",
            metadata_value,
            runtime_config.max_agent_metadata_bytes as usize,
        )?;
    }

    let wallet = build_unlinked_wallet(caller, label, metadata, timestamp_ns).await?;
    store::insert_wallet(wallet.clone());

    Ok(CreateWalletResponse { wallet })
}

pub(crate) fn list_my_wallets_internal(
    caller: Principal,
    pagination: Option<PaginationInput>,
) -> ListWalletsResponse {
    if caller == Principal::anonymous() {
        return ListWalletsResponse {
            items: vec![],
            total: 0,
        };
    }

    let wallets = if store::user_exists_for_principal(&caller) {
        store::list_wallets_by_owner(&caller)
    } else if store::is_agent_active(&caller) {
        store::get_wallet_by_agent_principal(&caller)
            .into_iter()
            .collect::<Vec<_>>()
    } else {
        vec![]
    };

    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);
    let items = wallets
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    ListWalletsResponse {
        items,
        total: wallets.len() as u64,
    }
}

pub(crate) fn get_wallet_internal(
    caller: Principal,
    wallet_id: String,
) -> ApiResult<GetWalletResponse> {
    ensure_non_anonymous_principal(caller, "caller")?;
    validate_client_provided_id("wallet_id", &wallet_id)?;
    let wallet = ensure_wallet_owner_or_active_bound_agent(caller, &wallet_id)?;

    Ok(GetWalletResponse { wallet })
}

pub(crate) fn list_wallet_requests_internal(
    caller: Principal,
    wallet_id: String,
    pagination: Option<PaginationInput>,
) -> ApiResult<ListWalletRequestsResponse> {
    ensure_non_anonymous_principal(caller, "caller")?;
    validate_client_provided_id("wallet_id", &wallet_id)?;
    ensure_wallet_owner_or_active_bound_agent(caller, &wallet_id)?;

    let all_requests = store::list_requests_by_wallet(&wallet_id);
    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);
    let items = all_requests
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    Ok(ListWalletRequestsResponse {
        items,
        total: all_requests.len() as u64,
    })
}

pub(crate) fn create_user_signup_invite_code_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: CreateUserSignupInviteCodeInput,
    random_seed: Vec<u8>,
) -> ApiResult<CreateUserSignupInviteCodeResponse> {
    ensure_controller(caller, is_controller)?;

    if let Some(expires_at_ns) = input.expires_at_ns {
        if expires_at_ns <= timestamp_ns {
            return Err(ApiError::new(
                ReasonCode::SIGNUP_INVITE_EXPIRED,
                "expires_at_ns must be in the future",
            ));
        }
    }

    let invite_id = store::next_signup_invite_id();
    let invite_code = build_signup_invite_code(&random_seed, &invite_id);
    let invite = UserSignupInvite {
        invite_id: invite_id.clone(),
        code_hash: hash_signup_invite_code(&invite_code),
        created_by: caller,
        status: SignupInviteStatus::Pending,
        expires_at_ns: input.expires_at_ns,
        claimed_by: None,
        claimed_at_ns: None,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };
    store::insert_user_signup_invite(invite);

    Ok(CreateUserSignupInviteCodeResponse {
        invite_id,
        invite_code,
        status: SignupInviteStatus::Pending,
        expires_at_ns: input.expires_at_ns,
    })
}

pub(crate) fn revoke_user_signup_invite_code_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    invite_id: String,
) -> ApiResult<SignupInviteStatus> {
    ensure_controller(caller, is_controller)?;
    validate_client_provided_id("invite_id", &invite_id)?;

    let Some(mut invite) = refresh_user_signup_invite_by_id(&invite_id, timestamp_ns) else {
        return Err(ApiError::new(
            ReasonCode::SIGNUP_INVITE_NOT_FOUND,
            format!("signup invite {invite_id} not found"),
        ));
    };

    match invite.status {
        SignupInviteStatus::Pending => {
            invite
                .transition_to(SignupInviteStatus::Revoked, timestamp_ns)
                .map_err(|error| {
                    ApiError::new(error.reason_code, "invalid signup invite transition")
                })?;
            store::update_user_signup_invite(invite.clone());
            Ok(invite.status)
        }
        SignupInviteStatus::Claimed => Err(ApiError::new(
            ReasonCode::SIGNUP_INVITE_ALREADY_CLAIMED,
            "signup invite has already been claimed",
        )),
        SignupInviteStatus::Revoked => Err(ApiError::new(
            ReasonCode::SIGNUP_INVITE_REVOKED,
            "signup invite is already revoked",
        )),
        SignupInviteStatus::Expired => Err(ApiError::new(
            ReasonCode::SIGNUP_INVITE_EXPIRED,
            "signup invite has already expired",
        )),
    }
}

pub(crate) fn list_user_signup_invite_codes_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    status: Option<SignupInviteStatus>,
    pagination: Option<PaginationInput>,
) -> ApiResult<ListUserSignupInviteCodesResponse> {
    ensure_controller(caller, is_controller)?;

    let invite_ids = if status == Some(SignupInviteStatus::Pending) {
        store::list_pending_user_signup_invite_ids()
    } else {
        store::list_user_signup_invite_ids()
    };

    let items = invite_ids
        .into_iter()
        .filter_map(|invite_id| refresh_user_signup_invite_by_id(&invite_id, timestamp_ns))
        .filter(|invite| {
            status
                .as_ref()
                .map(|expected| invite.status == *expected)
                .unwrap_or(true)
        })
        .map(|invite| invite.to_view())
        .collect::<Vec<_>>();

    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);
    let page = items
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();

    Ok(ListUserSignupInviteCodesResponse {
        items: page,
        total: items.len() as u64,
    })
}

pub(crate) fn create_agent_internal(
    caller: Principal,
    timestamp_ns: u64,
    is_controller: bool,
    input: CreateAgentInput,
) -> ApiResult<CreateAgentResponse> {
    ensure_controller(caller, is_controller)?;
    let runtime_config = store::runtime_config();
    validate_field_size(
        "label",
        &input.label,
        runtime_config.max_agent_label_bytes as usize,
    )?;
    if let Some(metadata) = input.metadata.as_ref() {
        validate_field_size(
            "metadata",
            metadata,
            runtime_config.max_agent_metadata_bytes as usize,
        )?;
    }
    if let Some(policy_binding) = input.policy_binding.as_ref() {
        validate_field_size(
            "policy_binding",
            policy_binding,
            runtime_config.max_client_provided_id_bytes as usize,
        )?;
        validate_policy_ids_for_binding(std::slice::from_ref(policy_binding))?;
    }
    ensure_non_anonymous_principal(input.principal, "agent principal")?;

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
        policy_binding: None,
        invited_by: None,
        invite_id: None,
        created_at_ns: timestamp_ns,
        updated_at_ns: timestamp_ns,
    };

    if let Some(policy_id) = input.policy_binding {
        if let Some(wallet) = store::get_wallet_by_agent_principal(&agent.principal) {
            validate_policy_ids_for_wallet_binding(
                wallet.owner_principal,
                std::slice::from_ref(&policy_id),
            )?;
            store::set_wallet_policy_binding(WalletPolicyBinding {
                wallet_id: wallet.wallet_id,
                policy_ids: vec![policy_id],
                updated_at_ns: timestamp_ns,
            });
        }
    }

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
    let runtime_config = store::runtime_config();
    let CreateAgentInviteInput {
        wallet_id,
        expected_principal,
        label,
        metadata,
        policy_binding,
        expires_at_ns,
    } = input;

    let (wallet_id, wallet_owner) = if let Some(wallet_id_value) = wallet_id {
        validate_client_provided_id("wallet_id", &wallet_id_value)?;
        let wallet = ensure_wallet_owner(caller, &wallet_id_value)?;
        if !is_controller && wallet.status != AgentStatus::Active {
            return Err(ApiError::new(
                ReasonCode::AGENT_NOT_ACTIVE,
                format!("wallet {wallet_id_value} is not active"),
            ));
        }
        (Some(wallet_id_value), Some(wallet.owner_principal))
    } else {
        ensure_controller(caller, is_controller)?;
        (None, None)
    };

    if let Some(expected_principal_value) = expected_principal.as_ref() {
        ensure_non_anonymous_principal(*expected_principal_value, "expected_principal")?;
    }
    if let Some(label_value) = label.as_ref() {
        validate_field_size(
            "label",
            label_value,
            runtime_config.max_agent_label_bytes as usize,
        )?;
    }
    if let Some(metadata_value) = metadata.as_ref() {
        validate_field_size(
            "metadata",
            metadata_value,
            runtime_config.max_agent_metadata_bytes as usize,
        )?;
    }
    if let Some(policy_binding_value) = policy_binding.as_ref() {
        validate_field_size(
            "policy_binding",
            policy_binding_value,
            runtime_config.max_client_provided_id_bytes as usize,
        )?;
        if let Some(owner) = wallet_owner {
            validate_policy_ids_for_wallet_binding(
                owner,
                std::slice::from_ref(policy_binding_value),
            )?;
        } else {
            validate_policy_ids_for_binding(std::slice::from_ref(policy_binding_value))?;
        }
    }

    let invite_id = store::next_invite_id();
    let invite_secret = build_invite_secret(&random_seed, &invite_id);

    let invite = AgentInvite {
        invite_id: invite_id.clone(),
        secret_hash: hash_invite_secret(&invite_secret),
        created_by: caller,
        wallet_id,
        expected_principal,
        label,
        metadata,
        policy_binding,
        status: InviteStatus::Pending,
        expires_at_ns,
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
        expires_at_ns,
    })
}

pub(crate) fn claim_agent_invite_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: ClaimAgentInviteInput,
) -> ApiResult<ClaimAgentInviteResponse> {
    let runtime_config = store::runtime_config();
    ensure_non_anonymous_principal(caller, "caller")?;
    validate_field_size(
        "invite_id",
        &input.invite_id,
        runtime_config.max_client_provided_id_bytes as usize,
    )?;
    validate_field_size(
        "invite_secret",
        &input.invite_secret,
        runtime_config.max_callback_failure_reason_bytes as usize,
    )?;
    if let Some(label_override) = input.label_override.as_ref() {
        validate_field_size(
            "label_override",
            label_override,
            runtime_config.max_invite_label_override_bytes as usize,
        )?;
    }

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

    let wallet = if let Some(wallet_id) = invite.wallet_id.as_ref() {
        let wallet = store::get_wallet(wallet_id).ok_or_else(|| {
            ApiError::new(
                ReasonCode::WALLET_NOT_FOUND,
                format!("wallet {wallet_id} not found"),
            )
        })?;
        if wallet.owner_principal != invite.created_by {
            return Err(ApiError::new(
                ReasonCode::UNAUTHORIZED_WALLET_OWNER,
                "invite creator is not wallet owner",
            ));
        }
        if wallet.agent_principal.is_some() {
            return Err(ApiError::new(
                ReasonCode::WALLET_ALREADY_EXISTS_FOR_AGENT_PRINCIPAL,
                format!("wallet {wallet_id} already has a linked agent"),
            ));
        }
        Some(wallet)
    } else {
        None
    };

    if let Some(policy_id) = invite.policy_binding.as_ref() {
        if let Some(wallet_ref) = wallet.as_ref() {
            validate_policy_ids_for_wallet_binding(
                wallet_ref.owner_principal,
                std::slice::from_ref(policy_id),
            )?;
        } else {
            validate_policy_ids_for_binding(std::slice::from_ref(policy_id))?;
        }
    }

    let agent = if let Some(existing_agent) = store::get_agent_by_principal(&caller) {
        if invite.wallet_id.is_none() {
            return Err(ApiError::new(
                ReasonCode::AGENT_ALREADY_EXISTS_FOR_PRINCIPAL,
                format!("agent already exists for principal {caller}"),
            ));
        }
        existing_agent
    } else {
        let agent = AgentRecord {
            agent_id: store::next_agent_id(),
            principal: caller,
            label: input
                .label_override
                .or_else(|| invite.label.clone())
                .unwrap_or_else(|| "agent".to_string()),
            metadata: invite.metadata.clone(),
            status: AgentStatus::Active,
            policy_binding: None,
            invited_by: Some(invite.created_by),
            invite_id: Some(invite.invite_id.clone()),
            created_at_ns: timestamp_ns,
            updated_at_ns: timestamp_ns,
        };
        store::insert_agent(agent.clone());
        agent
    };

    if let Some(mut wallet) = wallet {
        wallet.agent_principal = Some(caller);
        wallet.updated_at_ns = timestamp_ns;
        if let Some(policy_id) = invite.policy_binding.clone() {
            store::set_wallet_policy_binding(WalletPolicyBinding {
                wallet_id: wallet.wallet_id.clone(),
                policy_ids: vec![policy_id],
                updated_at_ns: timestamp_ns,
            });
        }
        store::update_wallet(wallet);
    }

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
    validate_client_provided_id("invite_id", &invite_id)?;

    let Some(mut invite) = refresh_invite(&invite_id, timestamp_ns) else {
        return Err(ApiError::new(
            ReasonCode::INVITE_NOT_FOUND,
            format!("invite {invite_id} not found"),
        ));
    };

    if !is_controller {
        let Some(wallet_id) = invite.wallet_id.clone() else {
            return Err(ApiError::new(
                ReasonCode::UNAUTHORIZED_CONTROLLER,
                "caller is not a canister controller",
            ));
        };
        if invite.created_by != caller {
            return Err(ApiError::new(
                ReasonCode::UNAUTHORIZED_WALLET_OWNER,
                "caller is not invite owner",
            ));
        }
        let wallet = store::get_wallet(&wallet_id).ok_or_else(|| {
            ApiError::new(
                ReasonCode::WALLET_NOT_FOUND,
                format!("wallet {wallet_id} not found"),
            )
        })?;
        if wallet.owner_principal != caller {
            return Err(ApiError::new(
                ReasonCode::UNAUTHORIZED_WALLET_OWNER,
                "caller is not wallet owner",
            ));
        }
    }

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
    validate_client_provided_id("agent_id", &agent_id)?;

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
    validate_client_provided_id("agent_id", &agent_id)?;
    let Some(agent) = store::get_agent(&agent_id) else {
        return Err(ApiError::new(
            ReasonCode::AGENT_NOT_FOUND,
            format!("agent {agent_id} not found"),
        ));
    };

    Ok(GetAgentResponse { agent })
}

pub(crate) fn get_invite_internal(
    timestamp_ns: u64,
    invite_id: String,
) -> ApiResult<GetInviteResponse> {
    validate_client_provided_id("invite_id", &invite_id)?;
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

    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);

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

pub(crate) fn list_my_agent_invites_internal(
    caller: Principal,
    timestamp_ns: u64,
    status: Option<InviteStatus>,
    pagination: Option<PaginationInput>,
) -> ApiResult<ListInvitesResponse> {
    ensure_non_anonymous_principal(caller, "caller")?;

    let mut items = store::list_invite_ids()
        .into_iter()
        .filter_map(|invite_id| refresh_invite(&invite_id, timestamp_ns))
        .filter(|invite| invite.created_by == caller)
        .filter(|invite| status.as_ref().map(|s| &invite.status == s).unwrap_or(true))
        .collect::<Vec<_>>();

    items.sort_by(|left, right| right.created_at_ns.cmp(&left.created_at_ns));
    let total = items.len() as u64;
    let (offset, limit) = resolve_pagination(pagination.as_ref(), DEFAULT_PAGE_LIMIT);
    let paged = items
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|invite| invite.to_view())
        .collect::<Vec<_>>();

    Ok(ListInvitesResponse {
        items: paged,
        total,
    })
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

fn refresh_user_signup_invite_by_hash(
    code_hash: &str,
    timestamp_ns: u64,
) -> Option<UserSignupInvite> {
    let invite = store::get_user_signup_invite_by_hash(code_hash)?;
    refresh_user_signup_invite_by_id(&invite.invite_id, timestamp_ns)
}

fn refresh_user_signup_invite_by_id(
    invite_id: &str,
    timestamp_ns: u64,
) -> Option<UserSignupInvite> {
    let mut invite = store::get_user_signup_invite(invite_id)?;

    if invite.status == SignupInviteStatus::Pending
        && invite
            .expires_at_ns
            .map(|expires_at_ns| timestamp_ns > expires_at_ns)
            .unwrap_or(false)
        && invite
            .transition_to(SignupInviteStatus::Expired, timestamp_ns)
            .is_ok()
    {
        store::update_user_signup_invite(invite.clone());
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
        let key = format!(
            "{policy_id}::{}::wallet::{}::{bucket_start_ns}",
            aggregation.id, request.wallet_id
        );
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
        let key = format!(
            "{policy_id}::{}::wallet::{}::{bucket_start_ns}",
            aggregation.id, request.wallet_id
        );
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

#[cfg(test)]
mod tests {
    use candid::Principal;
    use futures::executor::block_on;
    use hex::decode;

    use super::{
        claim_agent_invite_internal, controller_cancel_request_internal, create_agent_internal,
        create_agent_invite_internal, create_policy_internal,
        create_user_signup_invite_code_internal, create_wallet_internal,
        ensure_request_actor_with_audit, ethereum_address_from_sec1_pubkey,
        ethereum_address_from_uncompressed_pubkey, get_signup_policy_internal,
        list_my_wallets_internal, list_pending_approvals_internal, map_policy_load_error,
        persist_signed_evm_transaction_if_still_approved, persist_x402_header_if_still_approved,
        register_user_internal, set_wallet_policy_binding_internal,
        submit_agent_wallet_request_internal, wallet_derivation_path, AgentStatus,
        ClaimAgentInviteInput, ControllerCancelRequestInput, CreateAgentInput,
        CreateAgentInviteInput, CreatePolicyInput, CreateUserSignupInviteCodeInput,
        CreateWalletInput, InitArgs, RegisterUserInput, SetWalletPolicyBindingInput,
        SignupInviteStatus, SubmitAgentWalletRequestInput,
    };
    use crate::config::{RuntimeConfig, RuntimeConfigInput};
    use crate::domain::agent::AgentWallet;
    use crate::domain::audit::{AuditEventType, ReasonCode};
    use crate::domain::execution::SignedEvmTransaction;
    use crate::domain::policy::{ChainType, PolicyDecision, PolicyExplain, PolicySpec};
    use crate::domain::request::{
        AgentWalletRequest, EvmIntent, RequestIntent, RequestStatus, X402PaymentContext,
        X402RetryArtifacts,
    };
    use crate::state::store;

    fn principal(seed: u8) -> Principal {
        Principal::self_authenticating([seed; 32])
    }

    fn approved_request(request_id: &str, agent_principal: Principal) -> AgentWalletRequest {
        AgentWalletRequest {
            id: request_id.to_string(),
            wallet_id: "wlt-00000000000000000001".to_string(),
            submitted_by: agent_principal,
            agent_principal,
            intent: RequestIntent {
                method: "eth_sendTransaction".to_string(),
                chain_id: 8453,
                evm: EvmIntent::Transfer {
                    token: None,
                    to: "0x1111111111111111111111111111111111111111".to_string(),
                    amount: "10".to_string(),
                },
            },
            explanation: "test".to_string(),
            dedup_key: Some("dedup".to_string()),
            status: RequestStatus::Approved,
            policy_decision: PolicyDecision::AutoApprove,
            policy_explain: PolicyExplain {
                decision: PolicyDecision::AutoApprove,
                matched_rules: vec!["allow".to_string()],
                failed_conditions: vec![],
                reason_code: "policy_allow::matched".to_string(),
                evaluated_policies: vec!["pol-1".to_string()],
            },
            signed_tx: None,
            tx_hash: None,
            terminal_block_number: None,
            terminal_reason: None,
            spend_hold_released_at_ns: None,
            x402_payment: None,
            created_at_ns: 1,
            updated_at_ns: 1,
        }
    }

    fn active_wallet(wallet_id: &str, owner: Principal, agent_principal: Principal) -> AgentWallet {
        AgentWallet {
            wallet_id: wallet_id.to_string(),
            owner_principal: owner,
            agent_principal: Some(agent_principal),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        }
    }

    fn empty_policy_spec() -> PolicySpec {
        PolicySpec {
            rules: vec![],
            condition_sets: vec![],
            aggregations: vec![],
        }
    }

    #[test]
    fn create_agent_rejects_anonymous_principal() {
        store::reset_for_tests(vec![]);

        let result = create_agent_internal(
            principal(42),
            1,
            true,
            CreateAgentInput {
                principal: Principal::anonymous(),
                label: "anonymous".to_string(),
                metadata: None,
                policy_binding: None,
            },
        );

        let error = result.expect_err("anonymous principal must be rejected");
        assert_eq!(
            error.reason_code,
            ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED
        );
    }

    #[test]
    fn claim_agent_invite_rejects_anonymous_caller() {
        store::reset_for_tests(vec![]);

        let created = create_agent_invite_internal(
            principal(42),
            1,
            true,
            CreateAgentInviteInput {
                wallet_id: None,
                expected_principal: None,
                label: Some("agent".to_string()),
                metadata: None,
                policy_binding: None,
                expires_at_ns: 100,
            },
            vec![1, 2, 3, 4],
        )
        .expect("invite should be created");

        let result = claim_agent_invite_internal(
            Principal::anonymous(),
            2,
            ClaimAgentInviteInput {
                invite_id: created.invite_id,
                invite_secret: created.invite_secret,
                label_override: None,
            },
        );

        let error = result.expect_err("anonymous caller must be rejected");
        assert_eq!(
            error.reason_code,
            ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED
        );

        assert!(!store::agent_exists_for_principal(&Principal::anonymous()));
    }

    #[test]
    fn invite_expected_principal_rejects_anonymous() {
        store::reset_for_tests(vec![]);

        let result = create_agent_invite_internal(
            principal(42),
            1,
            true,
            CreateAgentInviteInput {
                wallet_id: None,
                expected_principal: Some(Principal::anonymous()),
                label: Some("agent".to_string()),
                metadata: None,
                policy_binding: None,
                expires_at_ns: 100,
            },
            vec![1, 2, 3, 4],
        );

        let error = result.expect_err("anonymous expected principal must be rejected");
        assert_eq!(
            error.reason_code,
            ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED
        );
    }

    #[test]
    fn sanity_create_agent_with_non_anonymous_principal_still_works() {
        store::reset_for_tests(vec![]);
        let agent_principal = principal(7);

        let created = create_agent_internal(
            principal(42),
            1,
            true,
            CreateAgentInput {
                principal: agent_principal,
                label: "ok".to_string(),
                metadata: None,
                policy_binding: None,
            },
        )
        .expect("non-anonymous principal should be accepted");

        assert_eq!(created.agent.status, AgentStatus::Active);
        assert_eq!(created.agent.principal, agent_principal);
    }

    #[test]
    fn stale_signed_transaction_write_is_rejected_after_terminalization() {
        store::reset_for_tests(vec![]);
        let controller = principal(42);
        let agent = principal(7);
        let request_id = "req-00000000000000000001";

        store::insert_request(approved_request(request_id, agent));
        controller_cancel_request_internal(
            controller,
            2,
            true,
            ControllerCancelRequestInput {
                request_id: request_id.to_string(),
                reason: Some("cancel".to_string()),
            },
        )
        .expect("controller cancellation should pass");

        let result = persist_signed_evm_transaction_if_still_approved(
            request_id,
            agent,
            3,
            SignedEvmTransaction {
                raw_tx_hex: "0x02".to_string(),
                tx_hash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                    .to_string(),
                from: "0x1111111111111111111111111111111111111111".to_string(),
                chain_id: 8453,
                nonce: "1".to_string(),
                gas_limit: "21000".to_string(),
                max_fee_per_gas: "1".to_string(),
                max_priority_fee_per_gas: "1".to_string(),
            },
        );

        let error = result.expect_err("stale write must fail");
        assert_eq!(
            error.reason_code,
            ReasonCode::invalid_transition(&RequestStatus::Cancelled, &RequestStatus::Processing)
        );
        let updated = store::get_request(request_id).expect("request should exist");
        assert_eq!(updated.status, RequestStatus::Cancelled);
        assert!(updated.signed_tx.is_none());
    }

    #[test]
    fn policy_load_error_mapping_is_centralized_and_stable() {
        let not_found =
            map_policy_load_error(store::LoadActivePolicyError::NotFound("pol-1".to_string()));
        assert_eq!(not_found.reason_code, "policy_not_found::pol-1");

        let inactive =
            map_policy_load_error(store::LoadActivePolicyError::Inactive("pol-2".to_string()));
        assert_eq!(inactive.reason_code, "policy_inactive::pol-2");

        let mismatch = map_policy_load_error(store::LoadActivePolicyError::ChainMismatch(
            "pol-3".to_string(),
        ));
        assert_eq!(mismatch.reason_code, "policy_binding_chain_mismatch::pol-3");

        let version_missing = map_policy_load_error(store::LoadActivePolicyError::VersionMissing(
            "pol-4".to_string(),
        ));
        assert_eq!(version_missing.reason_code, "policy_not_found::pol-4");
    }

    #[test]
    fn auth_guard_appends_deterministic_rejection_audit_event() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let attacker = principal(2);
        let request_id = "req-00000000000000000011";
        let request = approved_request(request_id, owner);
        store::insert_wallet(active_wallet(&request.wallet_id, owner, owner));
        store::insert_request(request.clone());

        let err = ensure_request_actor_with_audit(
            attacker,
            &request,
            request_id,
            ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
            "unauthorized",
            9,
        )
        .expect_err("unauthorized caller should fail");
        assert_eq!(err.reason_code, ReasonCode::UNAUTHORIZED_CALLBACK_CALLER);

        let events = store::get_audit_events(request_id);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, AuditEventType::AuthorizationRejected);
        assert_eq!(
            events[0].reason_code,
            ReasonCode::UNAUTHORIZED_CALLBACK_CALLER
        );
        assert_eq!(events[0].from_status, Some(RequestStatus::Approved));
        assert_eq!(events[0].to_status, Some(RequestStatus::Approved));
        assert_eq!(events[0].actor, attacker);
    }

    #[test]
    fn auth_guard_allows_linked_agent_when_caller_matches_request_agent_principal() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let linked_agent = principal(2);
        let other_wallet_agent = principal(3);
        let request_id = "req-00000000000000000012";
        let request_wallet_id = "wlt-00000000000000000011";
        let other_wallet_id = "wlt-00000000000000000012";

        store::insert_wallet(active_wallet(request_wallet_id, owner, linked_agent));
        store::insert_wallet(active_wallet(
            other_wallet_id,
            linked_agent,
            other_wallet_agent,
        ));

        let mut request = approved_request(request_id, linked_agent);
        request.wallet_id = request_wallet_id.to_string();
        request.submitted_by = owner;
        store::insert_request(request.clone());

        ensure_request_actor_with_audit(
            linked_agent,
            &request,
            request_id,
            ReasonCode::UNAUTHORIZED_CALLBACK_CALLER,
            "unauthorized",
            10,
        )
        .expect("linked request agent should be authorized");
        let events = store::get_audit_events(request_id);
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn auth_guard_ownership_rejection_audit_is_deterministic_when_caller_owns_another_wallet() {
        store::reset_for_tests(vec![]);
        let owner = principal(4);
        let attacker = principal(5);
        let attacker_wallet_agent = principal(6);
        let request_wallet_agent = principal(7);
        let request_id = "req-00000000000000000013";
        let request_wallet_id = "wlt-00000000000000000013";
        let attacker_wallet_id = "wlt-00000000000000000014";

        store::insert_wallet(active_wallet(
            request_wallet_id,
            owner,
            request_wallet_agent,
        ));
        store::insert_wallet(active_wallet(
            attacker_wallet_id,
            attacker,
            attacker_wallet_agent,
        ));

        let mut request = approved_request(request_id, request_wallet_agent);
        request.wallet_id = request_wallet_id.to_string();
        request.submitted_by = owner;
        store::insert_request(request.clone());

        let err = ensure_request_actor_with_audit(
            attacker,
            &request,
            request_id,
            ReasonCode::UNAUTHORIZED_SIGNER,
            "caller is not authorized to get signed payload",
            11,
        )
        .expect_err("owner mismatch must fail deterministically");
        assert_eq!(err.reason_code, ReasonCode::UNAUTHORIZED_SIGNER);

        let events = store::get_audit_events(request_id);
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.event_type, AuditEventType::AuthorizationRejected);
        assert_eq!(event.reason_code, ReasonCode::UNAUTHORIZED_SIGNER);
        assert_eq!(event.actor, attacker);
        assert_eq!(event.from_status, Some(RequestStatus::Approved));
        assert_eq!(event.to_status, Some(RequestStatus::Approved));
        assert_eq!(event.timestamp_ns, 11);
    }

    #[test]
    fn list_pending_approvals_filters_to_wallet_owner() {
        store::reset_for_tests(vec![]);
        let owner_a = principal(20);
        let owner_b = principal(21);
        let agent_a = principal(22);
        let agent_b = principal(23);
        let outsider = principal(24);

        let wallet_a = "wlt-00000000000000000021";
        let wallet_b = "wlt-00000000000000000022";
        let request_a_id = "req-00000000000000000021";
        let request_b_id = "req-00000000000000000022";

        store::insert_wallet(active_wallet(wallet_a, owner_a, agent_a));
        store::insert_wallet(active_wallet(wallet_b, owner_b, agent_b));

        let mut request_a = approved_request(request_a_id, agent_a);
        request_a.wallet_id = wallet_a.to_string();
        request_a.status = RequestStatus::PendingApproval;
        request_a.policy_decision = PolicyDecision::Escalate;
        request_a.policy_explain.decision = PolicyDecision::Escalate;
        store::insert_request(request_a);
        store::insert_pending_approval(request_a_id);

        let mut request_b = approved_request(request_b_id, agent_b);
        request_b.wallet_id = wallet_b.to_string();
        request_b.status = RequestStatus::PendingApproval;
        request_b.policy_decision = PolicyDecision::Escalate;
        request_b.policy_explain.decision = PolicyDecision::Escalate;
        store::insert_request(request_b);
        store::insert_pending_approval(request_b_id);

        let owner_a_list = list_pending_approvals_internal(owner_a, None);
        assert_eq!(owner_a_list.total, 1);
        assert_eq!(owner_a_list.items.len(), 1);
        assert_eq!(owner_a_list.items[0].request_id, request_a_id);

        let owner_b_list = list_pending_approvals_internal(owner_b, None);
        assert_eq!(owner_b_list.total, 1);
        assert_eq!(owner_b_list.items.len(), 1);
        assert_eq!(owner_b_list.items[0].request_id, request_b_id);

        let outsider_list = list_pending_approvals_internal(outsider, None);
        assert_eq!(outsider_list.total, 0);
        assert!(outsider_list.items.is_empty());
    }

    #[test]
    fn stale_x402_header_write_is_rejected_after_terminalization() {
        store::reset_for_tests(vec![]);
        let controller = principal(42);
        let agent = principal(7);
        let request_id = "req-00000000000000000001";

        let mut request = approved_request(request_id, agent);
        request.x402_payment = Some(X402PaymentContext {
            resource_origin: "https://api.example.com".to_string(),
            network: "eip155:8453".to_string(),
            asset: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string(),
            pay_to: "0x1111111111111111111111111111111111111111".to_string(),
            amount: 10,
            max_timeout_seconds: 30,
            facilitator_url: "https://facilitator.example".to_string(),
            retry_artifacts: X402RetryArtifacts::default(),
        });
        store::insert_request(request);

        controller_cancel_request_internal(
            controller,
            2,
            true,
            ControllerCancelRequestInput {
                request_id: request_id.to_string(),
                reason: Some("cancel".to_string()),
            },
        )
        .expect("controller cancellation should pass");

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
        let updated = store::get_request(request_id).expect("request should exist");
        assert_eq!(updated.status, RequestStatus::Cancelled);
        assert!(updated
            .x402_payment
            .expect("x402 context should exist")
            .retry_artifacts
            .payment_header
            .is_none());
    }

    #[test]
    fn init_accepts_config_only_args() {
        store::reset_for_tests(vec![]);

        let result = super::initialize_runtime(InitArgs { config: None });

        result.expect("init args without approvers should be accepted");
    }

    #[test]
    fn register_user_first_time_succeeds_for_non_anonymous_caller() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let caller = principal(70);
        let response = block_on(register_user_internal(
            caller,
            10,
            RegisterUserInput {
                display_name: Some("alice".to_string()),
                invite_code: None,
            },
        ))
        .expect("first registration should succeed");

        assert_eq!(response.user.principal, caller);
        assert_eq!(response.user.display_name.as_deref(), Some("alice"));
    }

    #[test]
    fn signup_policy_reflects_runtime_config_toggle() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(true),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );
        assert!(get_signup_policy_internal().require_signup_invite_code);

        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );
        assert!(!get_signup_policy_internal().require_signup_invite_code);
    }

    #[test]
    fn register_user_gated_mode_rejects_missing_or_invalid_invite() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(true),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let caller = principal(71);
        let missing_invite = block_on(register_user_internal(
            caller,
            10,
            RegisterUserInput {
                display_name: None,
                invite_code: None,
            },
        ))
        .expect_err("missing invite should fail");
        assert_eq!(
            missing_invite.reason_code,
            ReasonCode::SIGNUP_INVITE_REQUIRED
        );

        let invalid_invite = block_on(register_user_internal(
            caller,
            11,
            RegisterUserInput {
                display_name: None,
                invite_code: Some("not-valid".to_string()),
            },
        ))
        .expect_err("invalid invite should fail");
        assert_eq!(
            invalid_invite.reason_code,
            ReasonCode::SIGNUP_INVITE_NOT_FOUND
        );
    }

    #[test]
    fn register_user_claims_invite_code() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(true),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let controller = principal(42);
        let created = create_user_signup_invite_code_internal(
            controller,
            10,
            true,
            CreateUserSignupInviteCodeInput {
                expires_at_ns: Some(1_000),
            },
            vec![1, 2, 3, 4],
        )
        .expect("invite creation should succeed");

        let caller = principal(72);
        let response = block_on(register_user_internal(
            caller,
            20,
            RegisterUserInput {
                display_name: Some("bob".to_string()),
                invite_code: Some(created.invite_code.clone()),
            },
        ))
        .expect("registration should succeed with valid invite");
        assert_eq!(response.user.principal, caller);

        let invite =
            store::get_user_signup_invite(&created.invite_id).expect("invite should exist");
        assert_eq!(invite.status, SignupInviteStatus::Claimed);
        assert_eq!(invite.claimed_by, Some(caller));
        assert_eq!(invite.claimed_at_ns, Some(20));
    }

    #[test]
    fn register_user_is_idempotent_for_same_principal() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let caller = principal(73);
        let first = block_on(register_user_internal(
            caller,
            10,
            RegisterUserInput {
                display_name: Some("carol".to_string()),
                invite_code: None,
            },
        ))
        .expect("first registration should succeed");
        let second = block_on(register_user_internal(
            caller,
            50,
            RegisterUserInput {
                display_name: Some("different-name".to_string()),
                invite_code: None,
            },
        ))
        .expect("second registration should be idempotent");

        assert_eq!(first.user.user_id, second.user.user_id);
        assert_eq!(first.user.created_at_ns, second.user.created_at_ns);
        assert_eq!(first.user.display_name, second.user.display_name);
        assert_eq!(
            first.default_wallet.wallet_id,
            second.default_wallet.wallet_id
        );
    }

    #[test]
    fn register_user_creates_default_wallet_for_first_signup() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let caller = principal(75);
        let response = block_on(register_user_internal(
            caller,
            10,
            RegisterUserInput {
                display_name: Some("dora".to_string()),
                invite_code: None,
            },
        ))
        .expect("signup should succeed");

        assert_eq!(response.default_wallet.owner_principal, caller);
        assert_eq!(response.default_wallet.agent_principal, None);
        let owned = store::list_wallets_by_owner(&caller);
        assert_eq!(owned.len(), 1);
    }

    #[test]
    fn list_my_wallets_includes_wallet_linked_to_agent_principal() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let owner = principal(74);
        let invited_agent = principal(75);
        let registration = block_on(register_user_internal(
            owner,
            10,
            RegisterUserInput {
                display_name: Some("owner".to_string()),
                invite_code: None,
            },
        ))
        .expect("owner registration should succeed");

        let invite = create_agent_invite_internal(
            owner,
            11,
            false,
            CreateAgentInviteInput {
                wallet_id: Some(registration.default_wallet.wallet_id.clone()),
                expected_principal: Some(invited_agent),
                label: Some("invited-agent".to_string()),
                metadata: None,
                policy_binding: None,
                expires_at_ns: 10_000,
            },
            vec![1, 2, 3, 4],
        )
        .expect("invite should be created");

        claim_agent_invite_internal(
            invited_agent,
            12,
            ClaimAgentInviteInput {
                invite_id: invite.invite_id,
                invite_secret: invite.invite_secret,
                label_override: None,
            },
        )
        .expect("invite claim should succeed");

        let listed = list_my_wallets_internal(invited_agent, None);
        assert_eq!(listed.total, 1);
        assert_eq!(listed.items.len(), 1);
        assert_eq!(
            listed.items[0].wallet_id,
            registration.default_wallet.wallet_id
        );
        assert_eq!(listed.items[0].owner_principal, owner);
        assert_eq!(listed.items[0].agent_principal, Some(invited_agent));
    }

    #[test]
    fn one_owner_can_create_multiple_wallets() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );
        let owner = principal(74);
        block_on(register_user_internal(
            owner,
            10,
            RegisterUserInput {
                display_name: None,
                invite_code: None,
            },
        ))
        .expect("owner registration should succeed");

        let first = block_on(create_wallet_internal(
            owner,
            11,
            CreateWalletInput {
                label: "wallet-1".to_string(),
                metadata: None,
            },
        ))
        .expect("first wallet should succeed");

        let second = block_on(create_wallet_internal(
            owner,
            12,
            CreateWalletInput {
                label: "wallet-2".to_string(),
                metadata: Some("ops".to_string()),
            },
        ))
        .expect("second wallet should succeed");

        assert_ne!(first.wallet.wallet_id, second.wallet.wallet_id);
        let owned = store::list_wallets_by_owner(&owner);
        assert_eq!(owned.len(), 3);
    }

    #[test]
    fn submit_request_rejects_non_owner_wallet_access() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let controller = principal(42);
        let owner = principal(80);
        let attacker = principal(81);
        let wallet_agent = principal(82);

        block_on(register_user_internal(
            owner,
            10,
            RegisterUserInput {
                display_name: Some("owner".to_string()),
                invite_code: None,
            },
        ))
        .expect("owner registration should succeed");
        block_on(register_user_internal(
            attacker,
            11,
            RegisterUserInput {
                display_name: Some("attacker".to_string()),
                invite_code: None,
            },
        ))
        .expect("attacker registration should succeed");

        let policy = create_policy_internal(
            owner,
            12,
            false,
            CreatePolicyInput {
                owner_id: owner,
                chain_type: ChainType::Evm,
                spec: empty_policy_spec(),
            },
        )
        .expect("policy creation should succeed");
        let agent = create_agent_internal(
            controller,
            13,
            true,
            CreateAgentInput {
                principal: wallet_agent,
                label: "wallet-agent".to_string(),
                metadata: None,
                policy_binding: Some(policy.head.policy_id),
            },
        )
        .expect("agent creation should succeed");
        assert_eq!(agent.agent.principal, wallet_agent);

        let wallet = block_on(create_wallet_internal(
            owner,
            14,
            CreateWalletInput {
                label: "owner-wallet".to_string(),
                metadata: None,
            },
        ))
        .expect("wallet creation should succeed");
        let mut linked_wallet = wallet.wallet.clone();
        linked_wallet.agent_principal = Some(wallet_agent);
        store::update_wallet(linked_wallet);

        let err = submit_agent_wallet_request_internal(
            attacker,
            15,
            SubmitAgentWalletRequestInput {
                wallet_id: wallet.wallet.wallet_id,
                intent: RequestIntent {
                    method: "eth_sendTransaction".to_string(),
                    chain_id: 8453,
                    evm: EvmIntent::Transfer {
                        token: None,
                        to: "0x1111111111111111111111111111111111111111".to_string(),
                        amount: "10".to_string(),
                    },
                },
                explanation: "attack".to_string(),
                dedup_key: Some("wallet-owner-guard".to_string()),
            },
        )
        .expect_err("non-owner should be rejected deterministically");
        assert_eq!(err.reason_code, "unauthorized_wallet_owner");
    }

    #[test]
    fn submit_request_rejects_unlinked_wallet() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let owner = principal(82);
        let registration = block_on(register_user_internal(
            owner,
            10,
            RegisterUserInput {
                display_name: Some("owner".to_string()),
                invite_code: None,
            },
        ))
        .expect("owner registration should succeed");

        let err = submit_agent_wallet_request_internal(
            owner,
            11,
            SubmitAgentWalletRequestInput {
                wallet_id: registration.default_wallet.wallet_id,
                intent: RequestIntent {
                    method: "eth_sendTransaction".to_string(),
                    chain_id: 8453,
                    evm: EvmIntent::Transfer {
                        token: None,
                        to: "0x1111111111111111111111111111111111111111".to_string(),
                        amount: "10".to_string(),
                    },
                },
                explanation: "test".to_string(),
                dedup_key: Some("unlinked-wallet".to_string()),
            },
        )
        .expect_err("unlinked wallet should be rejected");

        assert_eq!(err.reason_code, ReasonCode::WALLET_AGENT_NOT_LINKED);
    }

    #[test]
    fn submit_request_allows_linked_agent_wallet_access() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let controller = principal(42);
        let owner = principal(83);
        let wallet_agent = principal(84);

        block_on(register_user_internal(
            owner,
            10,
            RegisterUserInput {
                display_name: Some("owner".to_string()),
                invite_code: None,
            },
        ))
        .expect("owner registration should succeed");
        create_agent_internal(
            controller,
            11,
            true,
            CreateAgentInput {
                principal: wallet_agent,
                label: "wallet-agent".to_string(),
                metadata: None,
                policy_binding: None,
            },
        )
        .expect("agent creation should succeed");

        let wallet = block_on(create_wallet_internal(
            owner,
            12,
            CreateWalletInput {
                label: "owner-wallet".to_string(),
                metadata: None,
            },
        ))
        .expect("wallet creation should succeed")
        .wallet;
        let mut linked_wallet = wallet.clone();
        linked_wallet.agent_principal = Some(wallet_agent);
        store::update_wallet(linked_wallet);

        let submitted = submit_agent_wallet_request_internal(
            wallet_agent,
            13,
            SubmitAgentWalletRequestInput {
                wallet_id: wallet.wallet_id.clone(),
                intent: RequestIntent {
                    method: "eth_sendTransaction".to_string(),
                    chain_id: 8453,
                    evm: EvmIntent::Transfer {
                        token: None,
                        to: "0x1111111111111111111111111111111111111111".to_string(),
                        amount: "10".to_string(),
                    },
                },
                explanation: "agent request".to_string(),
                dedup_key: Some("wallet-agent-submitter".to_string()),
            },
        )
        .expect("linked agent should be able to submit");

        let stored =
            store::get_request(&submitted.request_id).expect("request must be stored in state");
        assert_eq!(stored.wallet_id, wallet.wallet_id);
        assert_eq!(stored.submitted_by, wallet_agent);
        assert_eq!(stored.agent_principal, wallet_agent);
    }

    #[test]
    fn submit_request_persists_wallet_id_and_submitter() {
        store::reset_for_tests(vec![]);
        store::set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                require_signup_invite_code: Some(false),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        let controller = principal(42);
        let owner = principal(83);
        let wallet_agent = principal(84);

        block_on(register_user_internal(
            owner,
            10,
            RegisterUserInput {
                display_name: Some("owner".to_string()),
                invite_code: None,
            },
        ))
        .expect("owner registration should succeed");

        let policy = create_policy_internal(
            owner,
            11,
            false,
            CreatePolicyInput {
                owner_id: owner,
                chain_type: ChainType::Evm,
                spec: empty_policy_spec(),
            },
        )
        .expect("policy creation should succeed");
        let policy_id = policy.head.policy_id.clone();
        create_agent_internal(
            controller,
            12,
            true,
            CreateAgentInput {
                principal: wallet_agent,
                label: "wallet-agent".to_string(),
                metadata: None,
                policy_binding: Some(policy_id.clone()),
            },
        )
        .expect("agent creation should succeed");

        let wallet = block_on(create_wallet_internal(
            owner,
            13,
            CreateWalletInput {
                label: "owner-wallet".to_string(),
                metadata: None,
            },
        ))
        .expect("wallet creation should succeed")
        .wallet;
        let mut linked_wallet = wallet.clone();
        linked_wallet.agent_principal = Some(wallet_agent);
        store::update_wallet(linked_wallet);
        set_wallet_policy_binding_internal(
            owner,
            14,
            SetWalletPolicyBindingInput {
                wallet_id: wallet.wallet_id.clone(),
                policy_ids: vec![policy_id],
            },
        )
        .expect("wallet policy binding should succeed");

        let submitted = submit_agent_wallet_request_internal(
            owner,
            15,
            SubmitAgentWalletRequestInput {
                wallet_id: wallet.wallet_id.clone(),
                intent: RequestIntent {
                    method: "eth_sendTransaction".to_string(),
                    chain_id: 8453,
                    evm: EvmIntent::Transfer {
                        token: None,
                        to: "0x1111111111111111111111111111111111111111".to_string(),
                        amount: "10".to_string(),
                    },
                },
                explanation: "owner request".to_string(),
                dedup_key: Some("wallet-submitter-persist".to_string()),
            },
        )
        .expect("submission should succeed");

        let stored =
            store::get_request(&submitted.request_id).expect("request must be stored in state");
        assert_eq!(stored.wallet_id, wallet.wallet_id);
        assert_eq!(stored.submitted_by, owner);
        assert_eq!(stored.agent_principal, wallet_agent);
    }

    #[test]
    fn derivation_path_differs_across_wallet_ids() {
        let path_a = wallet_derivation_path("wlt-00000000000000000001");
        let path_b = wallet_derivation_path("wlt-00000000000000000002");

        assert_ne!(path_a, path_b);
    }

    #[test]
    fn evm_address_conversion_from_uncompressed_pubkey_is_deterministic() {
        let pubkey = decode(
            "0479be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798\
             483ada7726a3c4655da4fbfc0e1108a8fd17b448a68554199c47d08ffb10d4b8",
        )
        .expect("public key should decode");

        let address = ethereum_address_from_uncompressed_pubkey(&pubkey)
            .expect("public key should convert to address");
        assert_eq!(address, "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf");
    }

    #[test]
    fn evm_address_conversion_from_sec1_pubkey_is_deterministic() {
        let pubkey = decode("0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798")
            .expect("public key should decode");

        let address =
            ethereum_address_from_sec1_pubkey(&pubkey).expect("public key should convert");
        assert_eq!(address, "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf");
    }
}

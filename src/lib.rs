use candid::Principal;

use crate::api::dto::{
    ApiError, ApiResult, BuildX402PaymentHeaderInput, BuildX402PaymentHeaderResponse,
    GetRequestResponse, InitArgs, ListPendingApprovalsResponse, PaginationInput,
    PendingApprovalItem, SubmitAgentWalletRequestInput, SubmitAgentWalletRequestResponse,
    SubmitTxFinalityCallbackInput, SubmitTxHashCallbackInput, SubmitX402PaymentRequestInput,
    SubmitX402PaymentResultInput, X402PaymentFailureSource, X402PaymentResult,
};
use crate::domain::approval::ApprovalDecision;
use crate::domain::audit::{AuditEvent, AuditEventType, ReasonCode};
use crate::domain::execution::{
    build_signed_payload, is_valid_tx_hash, validate_preflight, GetSignedPayloadResponse,
    TxFinalityStatus,
};
use crate::domain::policy::{PolicyDecision, X402PolicyContext};
use crate::domain::request::{
    AgentWalletRequest, RequestIntent, RequestStatus, X402PaymentContext, X402RetryArtifacts,
};
use crate::domain::x402::{
    build_payment_header, parse_payment_required, select_exact_route, validate_facilitator_support,
    X402AcceptedRoute, X402Capability,
};
use crate::state::store;

pub mod api;
pub mod domain;
pub mod state;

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
fn get_signed_payload(request_id: String) -> ApiResult<GetSignedPayloadResponse> {
    get_signed_payload_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), request_id)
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
fn build_x402_payment_header(
    input: BuildX402PaymentHeaderInput,
) -> ApiResult<BuildX402PaymentHeaderResponse> {
    build_x402_payment_header_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::update]
fn submit_x402_payment_result(input: SubmitX402PaymentResultInput) -> ApiResult<RequestStatus> {
    submit_x402_payment_result_internal(ic_cdk::api::msg_caller(), ic_cdk::api::time(), input)
}

#[ic_cdk::query]
fn get_request(request_id: String) -> ApiResult<GetRequestResponse> {
    get_request_internal(request_id)
}

#[ic_cdk::query]
fn list_pending_approvals(pagination: Option<PaginationInput>) -> ListPendingApprovalsResponse {
    list_pending_approvals_internal(pagination)
}

pub(crate) fn submit_agent_wallet_request_internal(
    caller: Principal,
    timestamp_ns: u64,
    input: SubmitAgentWalletRequestInput,
) -> ApiResult<SubmitAgentWalletRequestResponse> {
    let SubmitAgentWalletRequestInput {
        chain,
        intent,
        explanation,
        dedup_key,
    } = input;

    if let Some(dedup_key_value) = dedup_key.as_ref() {
        if let Some(existing_request_id) =
            store::find_request_by_dedup_key(&caller, dedup_key_value)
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

    let request_id = store::next_request_id();
    let policy_explain = store::current_policy().evaluate(&intent);
    let policy_decision = policy_explain.decision.clone();

    let request = AgentWalletRequest {
        id: request_id.clone(),
        agent_principal: caller,
        chain,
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
        store::insert_dedup_key(&caller, &dedup_key_value, &request_id);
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
    let SubmitX402PaymentRequestInput {
        resource_origin,
        payment_required_header,
        facilitator_url,
        explanation,
        dedup_key,
    } = input;

    if let Some(dedup_key_value) = dedup_key.as_ref() {
        if let Some(existing_request_id) =
            store::find_request_by_dedup_key(&caller, dedup_key_value)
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

    let policy = store::current_policy();
    let requirement = parse_payment_required(&payment_required_header)
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;
    let selected_route = select_exact_route(&requirement, policy.x402_allowed_networks())
        .map_err(|error| ApiError::new(error.reason_code, error.message))?;

    let x402_policy_context = X402PolicyContext {
        resource_origin: resource_origin.clone(),
        network: selected_route.network.clone(),
        asset: selected_route.asset.clone(),
        pay_to: selected_route.pay_to.clone(),
        amount: selected_route.amount,
    };

    let policy_explain = policy.evaluate_x402("x402_payment", &x402_policy_context);
    let policy_decision = policy_explain.decision.clone();

    let request_id = store::next_request_id();
    let request = AgentWalletRequest {
        id: request_id.clone(),
        agent_principal: caller,
        chain: selected_route.network.clone(),
        intent: RequestIntent {
            method: "x402_payment".to_string(),
            to: selected_route.pay_to.clone(),
            amount: selected_route.amount,
        },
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
        store::insert_dedup_key(&caller, &dedup_key_value, &request_id);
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

pub(crate) fn build_x402_payment_header_internal(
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

    let selected_route = X402AcceptedRoute {
        scheme: "exact".to_string(),
        network: x402_context.network.clone(),
        amount: x402_context.amount,
        asset: x402_context.asset.clone(),
        pay_to: x402_context.pay_to.clone(),
        max_timeout_seconds: 0,
        extra: None,
    };

    let policy = store::current_policy();
    let supported_capabilities = input
        .supported_capabilities
        .iter()
        .map(|capability| X402Capability {
            scheme: capability.scheme.clone(),
            network: capability.network.clone(),
        })
        .collect::<Vec<_>>();

    validate_facilitator_support(
        &input.facilitator_url,
        policy.pinned_facilitators(),
        &supported_capabilities,
        &selected_route,
    )
    .map_err(|error| ApiError::new(error.reason_code, error.message))?;

    if !input
        .facilitator_url
        .eq_ignore_ascii_case(&x402_context.facilitator_url)
    {
        return Err(ApiError::new(
            ReasonCode::X402_UNPINNED_FACILITATOR,
            "facilitator URL mismatch for request",
        ));
    }

    let payment_header = build_payment_header(&input.request_id, &selected_route, &input.nonce);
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

    if request.x402_payment.is_none() {
        return Err(ApiError::new(
            ReasonCode::invalid_transition(
                &request.status,
                &RequestStatus::SubmittedWithPaymentHeader,
            ),
            "request is not an x402 request",
        ));
    }

    if store::record_x402_result_submission(&input.submission_id, &input.request_id).is_err() {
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

pub(crate) fn get_signed_payload_internal(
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

    let signed_payload = build_signed_payload(&request);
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

    if store::record_tx_hash(&input.tx_hash, &input.request_id).is_err() {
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
                reserved_spend_hold = store::reserve_spend_hold(
                    request_id,
                    request.agent_principal,
                    request.intent.amount,
                    timestamp_ns,
                );
            }

            if to_status.is_terminal() && store::release_spend_hold(request_id, timestamp_ns) {
                request.spend_hold_released_at_ns = Some(timestamp_ns);
                released_spend_hold = true;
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

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::api::dto::{
        BuildX402PaymentHeaderInput, SubmitAgentWalletRequestInput, SubmitTxFinalityCallbackInput,
        SubmitTxHashCallbackInput, SubmitX402PaymentRequestInput, SubmitX402PaymentResultInput,
        X402CapabilityInput, X402PaymentFailureSource, X402PaymentResult,
    };
    use crate::domain::approval::ApprovalDecision;
    use crate::domain::audit::{AuditEventType, ReasonCode};
    use crate::domain::execution::TxFinalityStatus;
    use crate::domain::policy::PolicyDecision;
    use crate::domain::request::{RequestIntent, RequestStatus};
    use crate::state::store;

    use super::{
        build_x402_payment_header_internal, get_request_internal, get_signed_payload_internal,
        list_pending_approvals_internal, submit_agent_wallet_request_internal,
        submit_request_approval_internal, submit_tx_finality_callback_internal,
        submit_tx_hash_callback_internal, submit_x402_payment_request_internal,
        submit_x402_payment_result_internal,
    };

    fn principal(seed: u8) -> Principal {
        Principal::self_authenticating([seed; 32])
    }

    fn reset_state(approvers: Vec<Principal>) {
        store::reset_for_tests(approvers);
    }

    fn submit_input(amount: u128) -> SubmitAgentWalletRequestInput {
        SubmitAgentWalletRequestInput {
            chain: "evm:8453".to_string(),
            intent: RequestIntent {
                method: "eth_sendTransaction".to_string(),
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount,
            },
            explanation: "test request".to_string(),
            dedup_key: Some("dedup-1".to_string()),
        }
    }

    fn submit_x402_input(
        resource_origin: &str,
        payment_required_header: &str,
        facilitator_url: &str,
        dedup_key: Option<&str>,
    ) -> SubmitX402PaymentRequestInput {
        SubmitX402PaymentRequestInput {
            resource_origin: resource_origin.to_string(),
            payment_required_header: payment_required_header.to_string(),
            facilitator_url: facilitator_url.to_string(),
            explanation: "x402 request".to_string(),
            dedup_key: dedup_key.map(str::to_string),
        }
    }

    fn valid_payment_required(network: &str, pay_to: &str, amount: &str) -> String {
        format!(
            r#"{{"x402Version":2,"accepts":[{{"scheme":"exact","network":"{network}","amount":"{amount}","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"{pay_to}","maxTimeoutSeconds":30}}]}}"#
        )
    }

    fn capability_list(network: &str) -> Vec<X402CapabilityInput> {
        vec![X402CapabilityInput {
            scheme: "exact".to_string(),
            network: network.to_string(),
        }]
    }

    #[test]
    fn submit_request_creates_record_and_audit_event() {
        reset_state(vec![principal(7)]);

        let response = submit_agent_wallet_request_internal(principal(1), 10, submit_input(100))
            .expect("submit should succeed");

        assert_eq!(response.status, RequestStatus::Approved);
        assert_eq!(response.policy_decision, PolicyDecision::AutoApprove);

        let request = get_request_internal(response.request_id)
            .expect("request must be retrievable after submission");
        assert_eq!(request.request.status, RequestStatus::Approved);
        assert_eq!(request.audit_events.len(), 3);
        assert_eq!(
            request.audit_events[0].event_type,
            AuditEventType::RequestCreated
        );
        assert_eq!(
            request.audit_events[1].event_type,
            AuditEventType::StatusTransition
        );
        assert_eq!(
            request.audit_events[2].event_type,
            AuditEventType::SpendHoldReserved
        );
    }

    #[test]
    fn escalated_request_is_inserted_into_pending_index() {
        reset_state(vec![principal(7)]);

        let response = submit_agent_wallet_request_internal(principal(1), 10, submit_input(5_000))
            .expect("submit should succeed");

        assert_eq!(response.status, RequestStatus::PendingApproval);
        assert_eq!(response.policy_decision, PolicyDecision::Escalate);

        let pending = list_pending_approvals_internal(None);
        assert_eq!(pending.items.len(), 1);
        assert_eq!(pending.items[0].request_id, response.request_id);
    }

    #[test]
    fn approval_decision_updates_status_and_removes_pending_index_entry() {
        let approver = principal(7);
        reset_state(vec![approver]);

        let submitted = submit_agent_wallet_request_internal(principal(1), 10, submit_input(5_000))
            .expect("submit should succeed");

        let status = submit_request_approval_internal(
            principal(7),
            11,
            submitted.request_id.clone(),
            ApprovalDecision::Approve,
        )
        .expect("approval should succeed");

        assert_eq!(status, RequestStatus::Approved);

        let pending = list_pending_approvals_internal(None);
        assert!(pending.items.is_empty());

        let request = get_request_internal(submitted.request_id)
            .expect("request should be retrievable post-approval");
        assert_eq!(request.request.status, RequestStatus::Approved);
    }

    #[test]
    fn repeated_approval_decision_returns_deterministic_transition_reason() {
        let approver = principal(7);
        reset_state(vec![approver]);

        let submitted = submit_agent_wallet_request_internal(principal(1), 10, submit_input(5_000))
            .expect("submit should succeed");

        submit_request_approval_internal(
            principal(7),
            11,
            submitted.request_id.clone(),
            ApprovalDecision::Approve,
        )
        .expect("first approval should succeed");

        let err = submit_request_approval_internal(
            principal(7),
            12,
            submitted.request_id,
            ApprovalDecision::Approve,
        )
        .expect_err("second approval should fail");

        assert_eq!(
            err.reason_code,
            ReasonCode::invalid_transition(&RequestStatus::Approved, &RequestStatus::Approved)
        );
    }

    #[test]
    fn duplicate_dedup_key_is_rejected_deterministically() {
        reset_state(vec![principal(7)]);

        submit_agent_wallet_request_internal(principal(1), 10, submit_input(100))
            .expect("first submit should succeed");

        let err = submit_agent_wallet_request_internal(principal(1), 11, submit_input(100))
            .expect_err("duplicate dedup key must fail");

        assert_eq!(err.reason_code, ReasonCode::DUPLICATE_DEDUP_KEY);
    }

    #[test]
    fn signed_payload_moves_request_to_processing() {
        reset_state(vec![principal(7)]);

        let submitted = submit_agent_wallet_request_internal(principal(1), 10, submit_input(100))
            .expect("submit should succeed");

        let signed = get_signed_payload_internal(principal(1), 11, submitted.request_id.clone())
            .expect("signed payload should be produced");
        assert_eq!(signed.status, RequestStatus::Processing);
        assert!(signed.signed_payload.signature_hex.starts_with("0x"));

        let request = get_request_internal(submitted.request_id).expect("request should exist");
        assert_eq!(request.request.status, RequestStatus::Processing);
        assert!(request.request.signed_payload.is_some());
    }

    #[test]
    fn callback_finality_releases_spend_hold() {
        reset_state(vec![principal(7)]);

        let submitted = submit_agent_wallet_request_internal(principal(1), 10, submit_input(100))
            .expect("submit should succeed");
        get_signed_payload_internal(principal(1), 11, submitted.request_id.clone())
            .expect("signed payload should be produced");
        submit_tx_hash_callback_internal(
            principal(1),
            12,
            SubmitTxHashCallbackInput {
                request_id: submitted.request_id.clone(),
                tx_hash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                    .to_string(),
            },
        )
        .expect("tx hash callback should succeed");

        let status = submit_tx_finality_callback_internal(
            principal(1),
            13,
            SubmitTxFinalityCallbackInput {
                request_id: submitted.request_id.clone(),
                status: TxFinalityStatus::Confirmed,
                block_number: Some(42),
                reason: None,
            },
        )
        .expect("finality callback should succeed");
        assert_eq!(status, RequestStatus::Confirmed);

        let request = get_request_internal(submitted.request_id).expect("request should exist");
        assert_eq!(request.request.status, RequestStatus::Confirmed);
        assert!(request.request.spend_hold_released_at_ns.is_some());
    }

    #[test]
    fn callback_replay_tx_hash_is_rejected() {
        reset_state(vec![principal(7)]);

        let first = submit_agent_wallet_request_internal(principal(1), 10, submit_input(100))
            .expect("first submit should succeed");
        let second = submit_agent_wallet_request_internal(
            principal(1),
            11,
            SubmitAgentWalletRequestInput {
                dedup_key: Some("dedup-2".to_string()),
                ..submit_input(101)
            },
        )
        .expect("second submit should succeed");

        get_signed_payload_internal(principal(1), 12, first.request_id.clone())
            .expect("sign first");
        get_signed_payload_internal(principal(1), 13, second.request_id.clone())
            .expect("sign second");

        let shared_hash = "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        submit_tx_hash_callback_internal(
            principal(1),
            14,
            SubmitTxHashCallbackInput {
                request_id: first.request_id.clone(),
                tx_hash: shared_hash.to_string(),
            },
        )
        .expect("first hash should succeed");

        let err = submit_tx_hash_callback_internal(
            principal(1),
            15,
            SubmitTxHashCallbackInput {
                request_id: second.request_id,
                tx_hash: shared_hash.to_string(),
            },
        )
        .expect_err("replayed hash should fail");
        assert_eq!(err.reason_code, ReasonCode::REPLAY_TX_HASH);
    }

    #[test]
    fn submit_x402_request_creates_context_and_auto_approves() {
        reset_state(vec![principal(7)]);

        let response = submit_x402_payment_request_internal(
            principal(1),
            10,
            submit_x402_input(
                "https://api.example.com",
                &valid_payment_required(
                    "eip155:8453",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                ),
                "https://facilitator.example",
                Some("x402-dedup-1"),
            ),
        )
        .expect("submit x402 should succeed");

        assert_eq!(response.status, RequestStatus::Approved);
        assert_eq!(response.policy_decision, PolicyDecision::AutoApprove);

        let request = get_request_internal(response.request_id).expect("request should exist");
        let context = request
            .request
            .x402_payment
            .expect("x402 context should exist");
        assert_eq!(context.resource_origin, "https://api.example.com");
        assert_eq!(context.network, "eip155:8453");
        assert_eq!(context.amount, 100);
        assert_eq!(context.asset, "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48");
    }

    #[test]
    fn build_x402_header_transitions_to_signed_payment_payload() {
        reset_state(vec![principal(7)]);

        let submitted = submit_x402_payment_request_internal(
            principal(1),
            10,
            submit_x402_input(
                "https://api.example.com",
                &valid_payment_required(
                    "eip155:8453",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                ),
                "https://facilitator.example",
                Some("x402-dedup-2"),
            ),
        )
        .expect("submit x402 should succeed");

        let header = build_x402_payment_header_internal(
            principal(1),
            11,
            BuildX402PaymentHeaderInput {
                request_id: submitted.request_id.clone(),
                facilitator_url: "https://facilitator.example".to_string(),
                supported_capabilities: capability_list("eip155:8453"),
                nonce: "nonce-1".to_string(),
            },
        )
        .expect("header build should succeed");
        assert_eq!(header.status, RequestStatus::SignedPaymentPayload);
        assert!(header.payment_header.contains("PAYMENT-SIGNATURE"));

        let request = get_request_internal(submitted.request_id).expect("request should exist");
        assert_eq!(request.request.status, RequestStatus::SignedPaymentPayload);
        assert_eq!(
            request
                .request
                .x402_payment
                .expect("x402 context should exist")
                .retry_artifacts
                .payment_header
                .as_deref(),
            Some(header.payment_header.as_str())
        );
    }

    #[test]
    fn x402_paid_and_delivered_releases_spend_hold() {
        reset_state(vec![principal(7)]);

        let submitted = submit_x402_payment_request_internal(
            principal(1),
            10,
            submit_x402_input(
                "https://api.example.com",
                &valid_payment_required(
                    "eip155:8453",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                ),
                "https://facilitator.example",
                Some("x402-dedup-3"),
            ),
        )
        .expect("submit x402 should succeed");

        build_x402_payment_header_internal(
            principal(1),
            11,
            BuildX402PaymentHeaderInput {
                request_id: submitted.request_id.clone(),
                facilitator_url: "https://facilitator.example".to_string(),
                supported_capabilities: capability_list("eip155:8453"),
                nonce: "nonce-2".to_string(),
            },
        )
        .expect("header build should succeed");

        let status = submit_x402_payment_result_internal(
            principal(1),
            12,
            SubmitX402PaymentResultInput {
                request_id: submitted.request_id.clone(),
                result: X402PaymentResult::PaidAndDelivered,
                payment_response: Some(r#"{"status":"ok"}"#.to_string()),
                failure_source: None,
                failure_detail: None,
                submission_id: "submission-1".to_string(),
            },
        )
        .expect("result should succeed");
        assert_eq!(status, RequestStatus::PaidAndDelivered);

        let request = get_request_internal(submitted.request_id).expect("request should exist");
        assert_eq!(request.request.status, RequestStatus::PaidAndDelivered);
        assert!(request.request.spend_hold_released_at_ns.is_some());
    }

    #[test]
    fn x402_result_replay_is_rejected() {
        reset_state(vec![principal(7)]);

        let submitted = submit_x402_payment_request_internal(
            principal(1),
            10,
            submit_x402_input(
                "https://api.example.com",
                &valid_payment_required(
                    "eip155:8453",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                ),
                "https://facilitator.example",
                Some("x402-dedup-4"),
            ),
        )
        .expect("submit x402 should succeed");
        build_x402_payment_header_internal(
            principal(1),
            11,
            BuildX402PaymentHeaderInput {
                request_id: submitted.request_id.clone(),
                facilitator_url: "https://facilitator.example".to_string(),
                supported_capabilities: capability_list("eip155:8453"),
                nonce: "nonce-3".to_string(),
            },
        )
        .expect("header build should succeed");

        submit_x402_payment_result_internal(
            principal(1),
            12,
            SubmitX402PaymentResultInput {
                request_id: submitted.request_id.clone(),
                result: X402PaymentResult::PaidAndDelivered,
                payment_response: Some(r#"{"status":"ok"}"#.to_string()),
                failure_source: None,
                failure_detail: None,
                submission_id: "submission-replay".to_string(),
            },
        )
        .expect("first result should succeed");

        let err = submit_x402_payment_result_internal(
            principal(1),
            13,
            SubmitX402PaymentResultInput {
                request_id: submitted.request_id,
                result: X402PaymentResult::PaidAndDelivered,
                payment_response: Some(r#"{"status":"ok"}"#.to_string()),
                failure_source: None,
                failure_detail: None,
                submission_id: "submission-replay".to_string(),
            },
        )
        .expect_err("replay should fail");
        assert_eq!(err.reason_code, ReasonCode::X402_RESULT_REPLAY);
    }

    #[test]
    fn x402_failure_mapping_is_deterministic() {
        reset_state(vec![principal(7)]);

        let submitted = submit_x402_payment_request_internal(
            principal(1),
            10,
            submit_x402_input(
                "https://api.example.com",
                &valid_payment_required(
                    "eip155:8453",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                ),
                "https://facilitator.example",
                Some("x402-dedup-5"),
            ),
        )
        .expect("submit x402 should succeed");
        build_x402_payment_header_internal(
            principal(1),
            11,
            BuildX402PaymentHeaderInput {
                request_id: submitted.request_id.clone(),
                facilitator_url: "https://facilitator.example".to_string(),
                supported_capabilities: capability_list("eip155:8453"),
                nonce: "nonce-4".to_string(),
            },
        )
        .expect("header build should succeed");

        let status = submit_x402_payment_result_internal(
            principal(1),
            12,
            SubmitX402PaymentResultInput {
                request_id: submitted.request_id.clone(),
                result: X402PaymentResult::PaymentFailed,
                payment_response: Some(r#"{"error":"insufficient_funds"}"#.to_string()),
                failure_source: Some(X402PaymentFailureSource::Facilitator),
                failure_detail: Some("insufficient_funds".to_string()),
                submission_id: "submission-failed".to_string(),
            },
        )
        .expect("failed result should succeed");
        assert_eq!(status, RequestStatus::PaymentFailed);

        let request = get_request_internal(submitted.request_id).expect("request should exist");
        assert_eq!(request.request.status, RequestStatus::PaymentFailed);
        let failure_reason = request
            .request
            .terminal_reason
            .expect("reason should exist");
        assert!(failure_reason.contains(ReasonCode::X402_FACILITATOR_ERROR));
    }
}

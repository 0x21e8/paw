use std::cell::RefCell;

use candid::Principal;

use crate::api::dto::{
    ApiError, ApiResult, GetRequestResponse, InitArgs, ListPendingApprovalsResponse,
    PaginationInput, PendingApprovalItem, SubmitAgentWalletRequestInput,
    SubmitAgentWalletRequestResponse,
};
use crate::domain::approval::ApprovalDecision;
use crate::domain::audit::{AuditEvent, AuditEventType, ReasonCode};
use crate::domain::policy::PolicyDecision;
use crate::domain::request::{AgentWalletRequest, RequestStatus};
use crate::state::store::AppState;

pub mod api;
pub mod domain;
pub mod state;

thread_local! {
    static STATE: RefCell<AppState> = RefCell::new(AppState::default());
}

#[ic_cdk::init]
fn init(args: InitArgs) {
    STATE.with(|state| {
        state.borrow_mut().set_approvers(args.approvers);
    });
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
    STATE.with(|state_cell| {
        let mut state = state_cell.borrow_mut();

        let request_id = state.next_request_id();
        let policy_explain = state.policy.evaluate(&input.intent);
        let policy_decision = policy_explain.decision.clone();

        let request = AgentWalletRequest {
            id: request_id.clone(),
            agent_principal: caller,
            chain: input.chain,
            intent: input.intent,
            explanation: input.explanation,
            dedup_key: input.dedup_key,
            status: RequestStatus::Created,
            policy_decision: policy_decision.clone(),
            policy_explain: policy_explain.clone(),
            created_at_ns: timestamp_ns,
            updated_at_ns: timestamp_ns,
        };

        state.insert_request(request);
        state.append_audit_event(AuditEvent {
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
            &mut state,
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
    })
}

pub(crate) fn submit_request_approval_internal(
    caller: Principal,
    timestamp_ns: u64,
    request_id: String,
    decision: ApprovalDecision,
) -> ApiResult<RequestStatus> {
    STATE.with(|state_cell| {
        let mut state = state_cell.borrow_mut();

        let Some(current_status) = state
            .get_request(&request_id)
            .map(|request| request.status.clone())
        else {
            return Err(ApiError::new(
                ReasonCode::REQUEST_NOT_FOUND,
                format!("request {request_id} not found"),
            ));
        };

        if !state.is_approver(&caller) {
            state.append_audit_event(AuditEvent {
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
            &mut state,
            &request_id,
            target_status,
            caller,
            timestamp_ns,
            reason_code.to_string(),
        )
    })
}

pub(crate) fn get_request_internal(request_id: String) -> ApiResult<GetRequestResponse> {
    STATE.with(|state_cell| {
        let state = state_cell.borrow();
        let Some(request) = state.get_request(&request_id).cloned() else {
            return Err(ApiError::new(
                ReasonCode::REQUEST_NOT_FOUND,
                format!("request {request_id} not found"),
            ));
        };

        Ok(GetRequestResponse {
            request,
            audit_events: state.get_audit_events(&request_id),
        })
    })
}

pub(crate) fn list_pending_approvals_internal(
    pagination: Option<PaginationInput>,
) -> ListPendingApprovalsResponse {
    STATE.with(|state_cell| {
        let state = state_cell.borrow();
        let all_pending_ids = state.pending_approval_ids();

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
                state
                    .get_request(request_id)
                    .map(|request| PendingApprovalItem {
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
    })
}

fn transition_request(
    state: &mut AppState,
    request_id: &str,
    target_status: RequestStatus,
    actor: Principal,
    timestamp_ns: u64,
    reason_code: String,
) -> ApiResult<RequestStatus> {
    let transition_outcome = {
        let Some(request) = state.get_request_mut(request_id) else {
            return Err(ApiError::new(
                ReasonCode::REQUEST_NOT_FOUND,
                format!("request {request_id} not found"),
            ));
        };

        let from_status = request.status.clone();

        match request.transition_to(target_status.clone(), timestamp_ns) {
            Ok(()) => Ok((from_status, request.status.clone())),
            Err(error) => Err((from_status, error.reason_code)),
        }
    };

    match transition_outcome {
        Ok((from_status, to_status)) => {
            if to_status == RequestStatus::PendingApproval {
                state.insert_pending_approval(request_id);
            }

            if from_status == RequestStatus::PendingApproval
                && matches!(to_status, RequestStatus::Approved | RequestStatus::Rejected)
            {
                state.remove_pending_approval(request_id);
            }

            state.append_audit_event(AuditEvent {
                request_id: request_id.to_string(),
                event_type: AuditEventType::StatusTransition,
                from_status: Some(from_status),
                to_status: Some(to_status.clone()),
                reason_code,
                actor,
                timestamp_ns,
            });

            Ok(to_status)
        }
        Err((from_status, error_reason_code)) => {
            state.append_audit_event(AuditEvent {
                request_id: request_id.to_string(),
                event_type: AuditEventType::TransitionRejected,
                from_status: Some(from_status),
                to_status: Some(target_status),
                reason_code: error_reason_code.clone(),
                actor,
                timestamp_ns,
            });

            Err(ApiError::new(
                error_reason_code,
                "illegal status transition",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::api::dto::SubmitAgentWalletRequestInput;
    use crate::domain::approval::ApprovalDecision;
    use crate::domain::audit::{AuditEventType, ReasonCode};
    use crate::domain::policy::PolicyDecision;
    use crate::domain::request::{RequestIntent, RequestStatus};
    use crate::state::store::AppState;

    use super::{
        get_request_internal, list_pending_approvals_internal,
        submit_agent_wallet_request_internal, submit_request_approval_internal, STATE,
    };

    fn principal(seed: u8) -> Principal {
        Principal::self_authenticating([seed; 32])
    }

    fn reset_state(approvers: Vec<Principal>) {
        STATE.with(|state_cell| {
            let mut state = AppState::default();
            state.set_approvers(approvers);
            *state_cell.borrow_mut() = state;
        });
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
        assert_eq!(request.audit_events.len(), 2);
        assert_eq!(
            request.audit_events[0].event_type,
            AuditEventType::RequestCreated
        );
        assert_eq!(
            request.audit_events[1].event_type,
            AuditEventType::StatusTransition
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
}

use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::request::RequestStatus;

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum AuditEventType {
    RequestCreated,
    StatusTransition,
    TransitionRejected,
    AuthorizationRejected,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AuditEvent {
    pub request_id: String,
    pub event_type: AuditEventType,
    pub from_status: Option<RequestStatus>,
    pub to_status: Option<RequestStatus>,
    pub reason_code: String,
    pub actor: Principal,
    pub timestamp_ns: u64,
}

pub struct ReasonCode;

impl ReasonCode {
    pub const POLICY_DEFAULT_DENY: &'static str = "policy_default_deny";
    pub const APPROVAL_APPROVED: &'static str = "approval_approved";
    pub const APPROVAL_REJECTED: &'static str = "approval_rejected";
    pub const UNAUTHORIZED_APPROVER: &'static str = "unauthorized_approver";
    pub const REQUEST_NOT_FOUND: &'static str = "request_not_found";
    pub const REQUEST_CREATED: &'static str = "request_created";

    pub fn policy_rule_deny(rule_id: &str) -> String {
        format!("policy_rule_deny::{rule_id}")
    }

    pub fn policy_rule_allow(rule_id: &str) -> String {
        format!("policy_rule_allow::{rule_id}")
    }

    pub fn policy_rule_escalate(rule_id: &str) -> String {
        format!("policy_rule_escalate::{rule_id}")
    }

    pub fn invalid_transition(from: &RequestStatus, to: &RequestStatus) -> String {
        format!(
            "invalid_transition::{}_{}",
            from.as_reason_fragment(),
            to.as_reason_fragment()
        )
    }
}

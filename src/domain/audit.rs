use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::request::RequestStatus;

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum AuditEventType {
    RequestCreated,
    StatusTransition,
    TransitionRejected,
    AuthorizationRejected,
    ExecutionMetadataUpdated,
    SpendHoldReserved,
    SpendHoldReleased,
    ReplayRejected,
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
    pub const UNAUTHORIZED_SIGNER: &'static str = "unauthorized_signer";
    pub const UNAUTHORIZED_CALLBACK_CALLER: &'static str = "unauthorized_callback_caller";
    pub const REQUEST_NOT_FOUND: &'static str = "request_not_found";
    pub const REQUEST_CREATED: &'static str = "request_created";
    pub const DUPLICATE_DEDUP_KEY: &'static str = "duplicate_dedup_key";
    pub const PREFLIGHT_UNSUPPORTED_METHOD: &'static str = "preflight_unsupported_method";
    pub const PREFLIGHT_INVALID_TO: &'static str = "preflight_invalid_to";
    pub const PREFLIGHT_INVALID_AMOUNT: &'static str = "preflight_invalid_amount";
    pub const SIGNED_PAYLOAD_ISSUED: &'static str = "signed_payload_issued";
    pub const TX_HASH_RECORDED: &'static str = "tx_hash_recorded";
    pub const TX_HASH_ALREADY_RECORDED: &'static str = "tx_hash_already_recorded";
    pub const TX_HASH_REQUIRED_FOR_FINALITY: &'static str = "tx_hash_required_for_finality";
    pub const TX_FINALITY_CONFIRMED: &'static str = "tx_finality_confirmed";
    pub const TX_FINALITY_FAILED: &'static str = "tx_finality_failed";
    pub const TX_FINALITY_CANCELLED: &'static str = "tx_finality_cancelled";
    pub const REPLAY_TX_HASH: &'static str = "replay_tx_hash";
    pub const SPEND_HOLD_RESERVED: &'static str = "spend_hold_reserved";
    pub const SPEND_HOLD_RELEASED: &'static str = "spend_hold_released";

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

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
    pub const POLICY_DEFAULT_OWNER_APPROVAL: &'static str = "policy_default_owner_approval";
    pub const APPROVAL_APPROVED: &'static str = "approval_approved";
    pub const APPROVAL_REJECTED: &'static str = "approval_rejected";
    pub const UNAUTHORIZED_APPROVER: &'static str = "unauthorized_approver";
    pub const UNAUTHORIZED_SIGNER: &'static str = "unauthorized_signer";
    pub const UNAUTHORIZED_CALLBACK_CALLER: &'static str = "unauthorized_callback_caller";
    pub const UNAUTHORIZED_WALLET_OWNER: &'static str = "unauthorized_wallet_owner";
    pub const UNAUTHORIZED_POLICY_CREATOR: &'static str = "unauthorized_policy_creator";
    pub const REQUEST_NOT_FOUND: &'static str = "request_not_found";
    pub const REQUEST_CREATED: &'static str = "request_created";
    pub const DUPLICATE_DEDUP_KEY: &'static str = "duplicate_dedup_key";
    pub const PREFLIGHT_UNSUPPORTED_METHOD: &'static str = "preflight_unsupported_method";
    pub const PREFLIGHT_INVALID_TO: &'static str = "preflight_invalid_to";
    pub const PREFLIGHT_INVALID_AMOUNT: &'static str = "preflight_invalid_amount";
    pub const PREFLIGHT_INVALID_CALLDATA: &'static str = "preflight_invalid_calldata";
    pub const EXECUTION_INVALID_NONCE: &'static str = "execution_invalid_nonce";
    pub const EXECUTION_INVALID_GAS_LIMIT: &'static str = "execution_invalid_gas_limit";
    pub const EXECUTION_INVALID_FEE: &'static str = "execution_invalid_fee";
    pub const EXECUTION_FEE_CAP_EXCEEDED: &'static str = "execution_fee_cap_exceeded";
    pub const EXECUTION_SIGNING_FAILED: &'static str = "execution_signing_failed";
    pub const SIGNING_FAILED: &'static str = "signing_failed";
    pub const SIGNED_PAYLOAD_ISSUED: &'static str = "signed_payload_issued";
    pub const SIGNED_EVM_TRANSACTION_BUILT: &'static str = "signed_evm_transaction_built";
    pub const TX_HASH_RECORDED: &'static str = "tx_hash_recorded";
    pub const TX_HASH_ALREADY_RECORDED: &'static str = "tx_hash_already_recorded";
    pub const TX_HASH_REQUIRED_FOR_FINALITY: &'static str = "tx_hash_required_for_finality";
    pub const TX_FINALITY_CONFIRMED: &'static str = "tx_finality_confirmed";
    pub const TX_FINALITY_FAILED: &'static str = "tx_finality_failed";
    pub const TX_FINALITY_CANCELLED: &'static str = "tx_finality_cancelled";
    pub const REPLAY_TX_HASH: &'static str = "replay_tx_hash";
    pub const SPEND_HOLD_RESERVED: &'static str = "spend_hold_reserved";
    pub const SPEND_HOLD_RELEASED: &'static str = "spend_hold_released";
    pub const X402_MALFORMED_PAYMENT_REQUIRED: &'static str = "x402_malformed_payment_required";
    pub const X402_INVALID_VERSION: &'static str = "x402_invalid_version";
    pub const X402_INVALID_AMOUNT_ENCODING: &'static str = "x402_invalid_amount_encoding";
    pub const X402_UNSUPPORTED_SCHEME: &'static str = "x402_unsupported_scheme";
    pub const X402_UNSUPPORTED_NETWORK: &'static str = "x402_unsupported_network";
    pub const X402_POLICY_ALLOW: &'static str = "x402_policy_allow";
    pub const X402_POLICY_RESOURCE_ORIGIN_DENY: &'static str = "x402_policy_resource_origin_deny";
    pub const X402_POLICY_NETWORK_DENY: &'static str = "x402_policy_network_deny";
    pub const X402_POLICY_ASSET_DENY: &'static str = "x402_policy_asset_deny";
    pub const X402_POLICY_PAY_TO_DENY: &'static str = "x402_policy_pay_to_deny";
    pub const X402_POLICY_AMOUNT_CAP_EXCEEDED: &'static str = "x402_policy_amount_cap_exceeded";
    pub const X402_UNPINNED_FACILITATOR: &'static str = "x402_unpinned_facilitator";
    pub const X402_FACILITATOR_CAPABILITY_MISMATCH: &'static str =
        "x402_facilitator_capability_mismatch";
    pub const X402_PAYMENT_HEADER_BUILT: &'static str = "x402_payment_header_built";
    pub const X402_PAYMENT_HEADER_SUBMITTED: &'static str = "x402_payment_header_submitted";
    pub const X402_PAID_AND_DELIVERED: &'static str = "x402_paid_and_delivered";
    pub const X402_PAYMENT_FAILED: &'static str = "x402_payment_failed";
    pub const X402_FACILITATOR_ERROR: &'static str = "x402_facilitator_error";
    pub const X402_PROTECTED_RESOURCE_ERROR: &'static str = "x402_protected_resource_error";
    pub const X402_RESULT_REPLAY: &'static str = "x402_result_replay";
    pub const X402_NONCE_REPLAY: &'static str = "x402_nonce_replay";
    pub const X402_TIMEOUT_EXCEEDED: &'static str = "x402_timeout_exceeded";
    pub const CONTROLLER_REQUEST_TERMINALIZED: &'static str = "controller_request_terminalized";
    pub const UNAUTHORIZED_CONTROLLER: &'static str = "unauthorized_controller";
    pub const AGENT_NOT_FOUND: &'static str = "agent_not_found";
    pub const AGENT_ALREADY_EXISTS_FOR_PRINCIPAL: &'static str =
        "agent_already_exists_for_principal";
    pub const AGENT_NOT_ACTIVE: &'static str = "agent_not_active";
    pub const ANONYMOUS_PRINCIPAL_NOT_ALLOWED: &'static str = "anonymous_principal_not_allowed";
    pub const INVITE_NOT_FOUND: &'static str = "invite_not_found";
    pub const INVITE_SECRET_GENERATION_FAILED: &'static str = "invite_secret_generation_failed";
    pub const INVITE_SECRET_MISMATCH: &'static str = "invite_secret_mismatch";
    pub const INVITE_PRINCIPAL_MISMATCH: &'static str = "invite_principal_mismatch";
    pub const INVITE_EXPIRED: &'static str = "invite_expired";
    pub const INVITE_REVOKED: &'static str = "invite_revoked";
    pub const INVITE_ALREADY_CLAIMED: &'static str = "invite_already_claimed";
    pub const USER_ALREADY_REGISTERED: &'static str = "user_already_registered";
    pub const USER_NOT_FOUND: &'static str = "user_not_found";
    pub const WALLET_NOT_FOUND: &'static str = "wallet_not_found";
    pub const WALLET_AGENT_NOT_LINKED: &'static str = "wallet_agent_not_linked";
    pub const WALLET_ALREADY_EXISTS_FOR_AGENT_PRINCIPAL: &'static str =
        "wallet_already_exists_for_agent_principal";
    pub const SIGNUP_INVITE_REQUIRED: &'static str = "signup_invite_required";
    pub const SIGNUP_INVITE_NOT_FOUND: &'static str = "signup_invite_not_found";
    pub const SIGNUP_INVITE_ALREADY_CLAIMED: &'static str = "signup_invite_already_claimed";
    pub const SIGNUP_INVITE_REVOKED: &'static str = "signup_invite_revoked";
    pub const SIGNUP_INVITE_EXPIRED: &'static str = "signup_invite_expired";
    pub const POLICY_CHANGE_NOT_FOUND: &'static str = "policy_change_not_found";
    pub const POLICY_CHANGE_NOT_PENDING: &'static str = "policy_change_not_pending";
    pub const POLICY_CHANGE_SUBMITTED: &'static str = "policy_change_submitted";
    pub const POLICY_CHANGE_APPROVED: &'static str = "policy_change_approved";
    pub const POLICY_CHANGE_REJECTED: &'static str = "policy_change_rejected";
    pub const POLICY_CHANGE_STALE_BASE_VERSION: &'static str = "policy_change_stale_base_version";

    pub fn policy_rule_deny(rule_id: &str) -> String {
        format!("policy_rule_deny::{rule_id}")
    }

    pub fn policy_rule_allow(rule_id: &str) -> String {
        format!("policy_rule_allow::{rule_id}")
    }

    pub fn policy_rule_escalate(rule_id: &str) -> String {
        format!("policy_rule_escalate::{rule_id}")
    }

    pub fn x402_missing_required_field(field: &str) -> String {
        format!("x402_missing_required_field::{field}")
    }

    pub fn policy_not_found(policy_id: &str) -> String {
        format!("policy_not_found::{policy_id}")
    }

    pub fn policy_binding_not_found(agent_id: &str) -> String {
        format!("policy_binding_not_found::{agent_id}")
    }

    pub fn policy_binding_chain_mismatch(policy_id: &str) -> String {
        format!("policy_binding_chain_mismatch::{policy_id}")
    }

    pub fn policy_inactive(policy_id: &str) -> String {
        format!("policy_inactive::{policy_id}")
    }

    pub fn policy_already_inactive(policy_id: &str) -> String {
        format!("policy_already_inactive::{policy_id}")
    }

    pub fn policy_already_active(policy_id: &str) -> String {
        format!("policy_already_active::{policy_id}")
    }

    pub fn x402_field_too_large(field: &str) -> String {
        format!("x402_field_too_large::{field}")
    }

    pub fn invalid_transition(from: &RequestStatus, to: &RequestStatus) -> String {
        format!(
            "invalid_transition::{}_{}",
            from.as_reason_fragment(),
            to.as_reason_fragment()
        )
    }
}

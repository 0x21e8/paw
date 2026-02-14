use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::approval::ApprovalDecision;
use crate::domain::audit::AuditEvent;
use crate::domain::execution::TxFinalityStatus;
use crate::domain::policy::{PolicyDecision, PolicyExplain};
use crate::domain::request::{AgentWalletRequest, RequestIntent, RequestStatus};

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct InitArgs {
    pub approvers: Vec<Principal>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitAgentWalletRequestInput {
    pub chain: String,
    pub intent: RequestIntent,
    pub explanation: String,
    pub dedup_key: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitAgentWalletRequestResponse {
    pub request_id: String,
    pub status: RequestStatus,
    pub policy_decision: PolicyDecision,
    pub policy_explain: PolicyExplain,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetRequestResponse {
    pub request: AgentWalletRequest,
    pub audit_events: Vec<AuditEvent>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PaginationInput {
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PendingApprovalItem {
    pub request_id: String,
    pub agent_principal: Principal,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListPendingApprovalsResponse {
    pub items: Vec<PendingApprovalItem>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ApiError {
    pub reason_code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(reason_code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            reason_code: reason_code.into(),
            message: message.into(),
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitRequestApprovalInput {
    pub request_id: String,
    pub decision: ApprovalDecision,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitTxHashCallbackInput {
    pub request_id: String,
    pub tx_hash: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitTxFinalityCallbackInput {
    pub request_id: String,
    pub status: TxFinalityStatus,
    pub block_number: Option<u64>,
    pub reason: Option<String>,
}

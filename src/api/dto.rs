use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::config::RuntimeConfigInput;
use crate::domain::agent::{
    AgentInviteView, AgentRecord, AgentWallet, HumanUser, UserSignupInviteView,
};
use crate::domain::audit::AuditEvent;
use crate::domain::execution::TxFinalityStatus;
use crate::domain::policy::{
    ChainType, PolicyChangeRequestRecord, PolicyChangeStatus, PolicyDecision, PolicyExplain,
    PolicyHead, PolicyLifecycleStatus, PolicySpec, PolicyVersionRecord, WalletPolicyBinding,
};
use crate::domain::request::{AgentWalletRequest, RequestIntent, RequestStatus};

pub use crate::domain::agent::{AgentStatus, InviteStatus, SignupInviteStatus};

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct InitArgs {
    #[serde(default)]
    pub config: Option<RuntimeConfigInput>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RegisterUserInput {
    pub display_name: Option<String>,
    pub invite_code: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RegisterUserResponse {
    pub user: HumanUser,
    pub default_wallet: AgentWallet,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetMyUserResponse {
    pub user: HumanUser,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SignupPolicyResponse {
    pub require_signup_invite_code: bool,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateWalletInput {
    pub label: String,
    pub metadata: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateWalletResponse {
    pub wallet: AgentWallet,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetWalletResponse {
    pub wallet: AgentWallet,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListWalletsResponse {
    pub items: Vec<AgentWallet>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListWalletRequestsResponse {
    pub items: Vec<AgentWalletRequest>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateUserSignupInviteCodeInput {
    pub expires_at_ns: Option<u64>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateUserSignupInviteCodeResponse {
    pub invite_id: String,
    pub invite_code: String,
    pub status: SignupInviteStatus,
    pub expires_at_ns: Option<u64>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListUserSignupInviteCodesResponse {
    pub items: Vec<UserSignupInviteView>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitAgentWalletRequestInput {
    pub wallet_id: String,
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
    pub audit_events_total: u64,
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
pub struct CreatePolicyInput {
    pub owner_id: Principal,
    pub chain_type: ChainType,
    pub spec: PolicySpec,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreatePolicyResponse {
    pub head: PolicyHead,
    pub version: PolicyVersionRecord,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitPolicyChangeInput {
    pub policy_id: String,
    pub base_version: u64,
    pub proposed_spec: PolicySpec,
    pub explanation: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitPolicyChangeResponse {
    pub change_request: PolicyChangeRequestRecord,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListPolicyChangeRequestsResponse {
    pub items: Vec<PolicyChangeRequestRecord>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SetWalletPolicyBindingInput {
    pub wallet_id: String,
    pub policy_ids: Vec<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SimulatePolicyDecisionInput {
    pub policy_ids: Vec<String>,
    pub method: String,
    pub intent: RequestIntent,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct UpdatePolicyLifecycleInput {
    pub policy_id: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListPoliciesResponse {
    pub items: Vec<PolicyHead>,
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
pub struct BuildSignedEvmTransactionInput {
    pub request_id: String,
    pub nonce: String,
    pub gas_limit: String,
    pub max_fee_per_gas: String,
    pub max_priority_fee_per_gas: String,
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

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ControllerCancelRequestInput {
    pub request_id: String,
    pub reason: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitX402PaymentRequestInput {
    pub wallet_id: String,
    pub resource_origin: String,
    pub payment_required_header: String,
    pub facilitator_url: String,
    pub explanation: String,
    pub dedup_key: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct X402CapabilityInput {
    pub scheme: String,
    pub network: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BuildX402PaymentHeaderInput {
    pub request_id: String,
    pub facilitator_url: String,
    pub supported_capabilities: Vec<X402CapabilityInput>,
    pub nonce: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BuildX402PaymentHeaderResponse {
    pub request_id: String,
    pub status: RequestStatus,
    pub payment_header: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum X402PaymentResult {
    PaidAndDelivered,
    PaymentFailed,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum X402PaymentFailureSource {
    Facilitator,
    ProtectedResource,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SubmitX402PaymentResultInput {
    pub request_id: String,
    pub result: X402PaymentResult,
    pub payment_response: Option<String>,
    pub failure_source: Option<X402PaymentFailureSource>,
    pub failure_detail: Option<String>,
    pub submission_id: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateAgentInput {
    pub principal: Principal,
    pub label: String,
    pub metadata: Option<String>,
    pub policy_binding: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateAgentResponse {
    pub agent: AgentRecord,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateAgentInviteInput {
    pub wallet_id: Option<String>,
    pub expected_principal: Option<Principal>,
    pub label: Option<String>,
    pub metadata: Option<String>,
    pub policy_binding: Option<String>,
    pub expires_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateAgentInviteResponse {
    pub invite_id: String,
    pub invite_secret: String,
    pub status: InviteStatus,
    pub expires_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ClaimAgentInviteInput {
    pub invite_id: String,
    pub invite_secret: String,
    pub label_override: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ClaimAgentInviteResponse {
    pub agent: AgentRecord,
    pub invite_status: InviteStatus,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetAgentResponse {
    pub agent: AgentRecord,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListAgentsResponse {
    pub items: Vec<AgentRecord>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetInviteResponse {
    pub invite: AgentInviteView,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListInvitesResponse {
    pub items: Vec<AgentInviteView>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetPolicyVersionResponse {
    pub version: PolicyVersionRecord,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetPolicyBindingResponse {
    pub binding: WalletPolicyBinding,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListPolicyVersionsResponse {
    pub items: Vec<PolicyVersionRecord>,
    pub total: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListPoliciesByStatusInput {
    pub status: Option<PolicyLifecycleStatus>,
    pub pagination: Option<PaginationInput>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ListPolicyChangeInput {
    pub status: Option<PolicyChangeStatus>,
    pub pagination: Option<PaginationInput>,
}

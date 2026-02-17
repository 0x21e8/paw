use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::audit::ReasonCode;
use crate::domain::execution::SignedEvmTransaction;
use crate::domain::policy::{PolicyDecision, PolicyExplain};

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum RequestStatus {
    Created,
    PendingApproval,
    Approved,
    SignedPaymentPayload,
    SubmittedWithPaymentHeader,
    PaidAndDelivered,
    PaymentFailed,
    Processing,
    Confirmed,
    Cancelled,
    Rejected,
    Failed,
}

impl RequestStatus {
    pub fn as_reason_fragment(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::PendingApproval => "pending_approval",
            Self::Approved => "approved",
            Self::SignedPaymentPayload => "signed_payment_payload",
            Self::SubmittedWithPaymentHeader => "submitted_with_payment_header",
            Self::PaidAndDelivered => "paid_and_delivered",
            Self::PaymentFailed => "payment_failed",
            Self::Processing => "processing",
            Self::Confirmed => "confirmed",
            Self::Cancelled => "cancelled",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Rejected
                | Self::Failed
                | Self::Confirmed
                | Self::Cancelled
                | Self::PaidAndDelivered
                | Self::PaymentFailed
        )
    }
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum EvmIntent {
    Transfer {
        token: Option<String>,
        to: String,
        amount: String,
    },
    Approve {
        token: String,
        spender: String,
        amount: String,
    },
    ContractCall {
        to: String,
        calldata: String,
        value: Option<String>,
    },
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RequestIntent {
    pub method: String,
    pub chain_id: u64,
    pub evm: EvmIntent,
}

impl RequestIntent {
    pub fn chain_ref(&self) -> String {
        format!("eip155:{}", self.chain_id)
    }

    pub fn target_for_canonical_payload(&self) -> Option<&str> {
        match &self.evm {
            EvmIntent::Transfer { to, .. } => Some(to),
            EvmIntent::Approve { spender, .. } => Some(spender),
            EvmIntent::ContractCall { to, .. } => Some(to),
        }
    }

    pub fn amount_for_hold(&self) -> Option<u128> {
        match &self.evm {
            EvmIntent::Transfer { amount, .. } => amount.parse::<u128>().ok(),
            EvmIntent::Approve { amount, .. } => amount.parse::<u128>().ok(),
            EvmIntent::ContractCall { value, .. } => value
                .as_ref()
                .and_then(|raw| raw.parse::<u128>().ok())
                .or(Some(0)),
        }
    }

    pub fn amount_for_canonical_payload(&self) -> String {
        match &self.evm {
            EvmIntent::Transfer { amount, .. } => amount.clone(),
            EvmIntent::Approve { amount, .. } => amount.clone(),
            EvmIntent::ContractCall { value, .. } => {
                value.clone().unwrap_or_else(|| "0".to_string())
            }
        }
    }
}

#[derive(
    CandidType, Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord,
)]
pub struct X402RetryArtifacts {
    pub payment_required_header: Option<String>,
    pub payment_header: Option<String>,
    pub payment_response: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct X402PaymentContext {
    pub resource_origin: String,
    pub network: String,
    pub asset: String,
    pub pay_to: String,
    pub amount: u128,
    #[serde(default)]
    pub max_timeout_seconds: u64,
    pub facilitator_url: String,
    #[serde(default)]
    pub retry_artifacts: X402RetryArtifacts,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentWalletRequest {
    pub id: String,
    pub wallet_id: String,
    pub submitted_by: Principal,
    pub agent_principal: Principal,
    pub intent: RequestIntent,
    pub explanation: String,
    pub dedup_key: Option<String>,
    pub status: RequestStatus,
    pub policy_decision: PolicyDecision,
    pub policy_explain: PolicyExplain,
    #[serde(default)]
    pub signed_tx: Option<SignedEvmTransaction>,
    #[serde(default)]
    pub tx_hash: Option<String>,
    #[serde(default)]
    pub terminal_block_number: Option<u64>,
    #[serde(default)]
    pub terminal_reason: Option<String>,
    #[serde(default)]
    pub spend_hold_released_at_ns: Option<u64>,
    #[serde(default)]
    pub x402_payment: Option<X402PaymentContext>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionError {
    pub from: RequestStatus,
    pub to: RequestStatus,
    pub reason_code: String,
}

impl AgentWalletRequest {
    pub fn transition_to(
        &mut self,
        target_status: RequestStatus,
        updated_at_ns: u64,
    ) -> Result<(), TransitionError> {
        if !is_valid_transition(&self.status, &target_status) {
            let reason_code = ReasonCode::invalid_transition(&self.status, &target_status);
            return Err(TransitionError {
                from: self.status.clone(),
                to: target_status,
                reason_code,
            });
        }

        self.status = target_status;
        self.updated_at_ns = updated_at_ns;
        Ok(())
    }
}

pub fn is_valid_transition(from: &RequestStatus, to: &RequestStatus) -> bool {
    matches!(
        (from, to),
        (RequestStatus::Created, RequestStatus::Approved)
            | (RequestStatus::Created, RequestStatus::PendingApproval)
            | (RequestStatus::Created, RequestStatus::Rejected)
            | (RequestStatus::PendingApproval, RequestStatus::Approved)
            | (RequestStatus::PendingApproval, RequestStatus::Rejected)
            | (RequestStatus::Approved, RequestStatus::Processing)
            | (RequestStatus::Approved, RequestStatus::SignedPaymentPayload)
            | (RequestStatus::Created, RequestStatus::Cancelled)
            | (RequestStatus::PendingApproval, RequestStatus::Cancelled)
            | (RequestStatus::Approved, RequestStatus::Cancelled)
            | (RequestStatus::Processing, RequestStatus::Confirmed)
            | (RequestStatus::Processing, RequestStatus::Failed)
            | (RequestStatus::Processing, RequestStatus::Cancelled)
            | (
                RequestStatus::SignedPaymentPayload,
                RequestStatus::SubmittedWithPaymentHeader
            )
            | (
                RequestStatus::SignedPaymentPayload,
                RequestStatus::Cancelled
            )
            | (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaidAndDelivered
            )
            | (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaymentFailed
            )
            | (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::Cancelled
            )
            | (RequestStatus::Approved, RequestStatus::Failed)
    )
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::domain::policy::{PolicyDecision, PolicyExplain};

    use super::{is_valid_transition, AgentWalletRequest, EvmIntent, RequestIntent, RequestStatus};

    fn sample_request(status: RequestStatus) -> AgentWalletRequest {
        AgentWalletRequest {
            id: "req-00000000000000000001".to_string(),
            wallet_id: "wlt-00000000000000000001".to_string(),
            submitted_by: Principal::anonymous(),
            agent_principal: Principal::anonymous(),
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
            dedup_key: None,
            status,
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

    #[test]
    fn valid_transitions_succeed() {
        let transitions = vec![
            (RequestStatus::Created, RequestStatus::Approved),
            (RequestStatus::Created, RequestStatus::PendingApproval),
            (RequestStatus::Created, RequestStatus::Rejected),
            (RequestStatus::Created, RequestStatus::Cancelled),
            (RequestStatus::PendingApproval, RequestStatus::Approved),
            (RequestStatus::PendingApproval, RequestStatus::Rejected),
            (RequestStatus::PendingApproval, RequestStatus::Cancelled),
            (RequestStatus::Approved, RequestStatus::Failed),
            (RequestStatus::Approved, RequestStatus::Cancelled),
            (RequestStatus::Approved, RequestStatus::Processing),
            (RequestStatus::Processing, RequestStatus::Confirmed),
            (RequestStatus::Processing, RequestStatus::Failed),
            (RequestStatus::Processing, RequestStatus::Cancelled),
            (RequestStatus::Approved, RequestStatus::SignedPaymentPayload),
            (
                RequestStatus::SignedPaymentPayload,
                RequestStatus::SubmittedWithPaymentHeader,
            ),
            (
                RequestStatus::SignedPaymentPayload,
                RequestStatus::Cancelled,
            ),
            (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaidAndDelivered,
            ),
            (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaymentFailed,
            ),
            (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::Cancelled,
            ),
        ];

        for (from, to) in transitions {
            assert!(is_valid_transition(&from, &to));
            let mut request = sample_request(from);
            request
                .transition_to(to.clone(), 2)
                .expect("valid transition should pass");
            assert_eq!(request.status, to);
            assert_eq!(request.updated_at_ns, 2);
        }
    }

    #[test]
    fn invalid_transition_returns_reason_code() {
        let mut request = sample_request(RequestStatus::Rejected);
        let err = request
            .transition_to(RequestStatus::Approved, 2)
            .expect_err("terminal request cannot be re-opened");

        assert_eq!(err.reason_code, "invalid_transition::rejected_approved");
        assert_eq!(request.status, RequestStatus::Rejected);
        assert_eq!(request.updated_at_ns, 1);
    }

    #[test]
    fn intent_helpers_are_deterministic() {
        let intent = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::ContractCall {
                to: "0x1111111111111111111111111111111111111111".to_string(),
                calldata: "0xa9059cbb00000000".to_string(),
                value: None,
            },
        };

        assert_eq!(intent.chain_ref(), "eip155:8453");
        assert_eq!(
            intent.target_for_canonical_payload(),
            Some("0x1111111111111111111111111111111111111111")
        );
        assert_eq!(intent.amount_for_hold(), Some(0));
        assert_eq!(intent.amount_for_canonical_payload(), "0".to_string());
    }
}

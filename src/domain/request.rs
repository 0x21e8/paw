use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::audit::ReasonCode;
use crate::domain::execution::SignedPayload;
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
pub struct RequestIntent {
    pub method: String,
    pub to: String,
    pub amount: u128,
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
    pub facilitator_url: String,
    #[serde(default)]
    pub retry_artifacts: X402RetryArtifacts,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentWalletRequest {
    pub id: String,
    pub agent_principal: Principal,
    pub chain: String,
    pub intent: RequestIntent,
    pub explanation: String,
    pub dedup_key: Option<String>,
    pub status: RequestStatus,
    pub policy_decision: PolicyDecision,
    pub policy_explain: PolicyExplain,
    #[serde(default)]
    pub signed_payload: Option<SignedPayload>,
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
            | (RequestStatus::Processing, RequestStatus::Confirmed)
            | (RequestStatus::Processing, RequestStatus::Failed)
            | (RequestStatus::Processing, RequestStatus::Cancelled)
            | (
                RequestStatus::SignedPaymentPayload,
                RequestStatus::SubmittedWithPaymentHeader
            )
            | (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaidAndDelivered
            )
            | (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaymentFailed
            )
            | (RequestStatus::Approved, RequestStatus::Failed)
    )
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::domain::policy::{PolicyDecision, PolicyExplain};

    use super::{is_valid_transition, AgentWalletRequest, RequestIntent, RequestStatus};

    fn sample_request(status: RequestStatus) -> AgentWalletRequest {
        AgentWalletRequest {
            id: "req-00000000000000000001".to_string(),
            agent_principal: Principal::anonymous(),
            chain: "evm:8453".to_string(),
            intent: RequestIntent {
                method: "eth_sendTransaction".to_string(),
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount: 10,
            },
            explanation: "test".to_string(),
            dedup_key: None,
            status,
            policy_decision: PolicyDecision::AutoApprove,
            policy_explain: PolicyExplain {
                decision: PolicyDecision::AutoApprove,
                matched_rules: vec!["allow".to_string()],
                failed_conditions: vec![],
                reason_code: "policy_rule_allow::allow".to_string(),
            },
            signed_payload: None,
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
            (RequestStatus::PendingApproval, RequestStatus::Approved),
            (RequestStatus::PendingApproval, RequestStatus::Rejected),
            (RequestStatus::Approved, RequestStatus::Failed),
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
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaidAndDelivered,
            ),
            (
                RequestStatus::SubmittedWithPaymentHeader,
                RequestStatus::PaymentFailed,
            ),
        ];

        for (from, to) in transitions {
            assert!(is_valid_transition(&from, &to));
            let mut request = sample_request(from);
            request
                .transition_to(to.clone(), 2)
                .expect("transition should be valid");
            assert_eq!(request.status, to);
            assert_eq!(request.updated_at_ns, 2);
        }
    }

    #[test]
    fn illegal_transitions_fail_with_invalid_transition_reason() {
        let mut request = sample_request(RequestStatus::Created);
        let err = request
            .transition_to(RequestStatus::Failed, 2)
            .expect_err("transition should fail");

        assert_eq!(err.reason_code, "invalid_transition::created_failed");
    }

    #[test]
    fn terminal_statuses_cannot_transition_further() {
        for terminal_status in [
            RequestStatus::Rejected,
            RequestStatus::Failed,
            RequestStatus::Confirmed,
            RequestStatus::Cancelled,
            RequestStatus::PaidAndDelivered,
            RequestStatus::PaymentFailed,
        ] {
            let mut request = sample_request(terminal_status.clone());
            let err = request
                .transition_to(RequestStatus::Approved, 2)
                .expect_err("terminal transitions must fail");

            assert_eq!(
                err.reason_code,
                format!(
                    "invalid_transition::{}_approved",
                    terminal_status.as_reason_fragment()
                )
            );
        }
    }
}

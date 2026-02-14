use candid::CandidType;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::domain::audit::ReasonCode;
use crate::domain::request::{AgentWalletRequest, RequestIntent, RequestStatus};

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SignedPayload {
    pub canonical_payload: String,
    pub signature_hex: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GetSignedPayloadResponse {
    pub request_id: String,
    pub status: RequestStatus,
    pub signed_payload: SignedPayload,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum TxFinalityStatus {
    Confirmed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreflightError {
    pub reason_code: String,
    pub message: String,
}

pub fn validate_preflight(intent: &RequestIntent) -> Result<(), PreflightError> {
    if intent.method != "eth_sendTransaction" {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_UNSUPPORTED_METHOD.to_string(),
            message: "unsupported method for signing preflight".to_string(),
        });
    }

    if !is_valid_evm_address(&intent.to) {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
            message: "invalid recipient address".to_string(),
        });
    }

    if intent.amount == 0 {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_INVALID_AMOUNT.to_string(),
            message: "amount must be greater than zero".to_string(),
        });
    }

    Ok(())
}

pub fn build_signed_payload(request: &AgentWalletRequest) -> SignedPayload {
    let canonical_payload = format!(
        "request_id={}|chain={}|method={}|to={}|amount={}|created_at_ns={}",
        request.id,
        request.chain,
        request.intent.method,
        request.intent.to.to_ascii_lowercase(),
        request.intent.amount,
        request.created_at_ns
    );

    let signature = Sha256::digest(canonical_payload.as_bytes());

    SignedPayload {
        canonical_payload,
        signature_hex: format!("0x{}", hex_bytes(signature.as_slice())),
    }
}

pub fn is_valid_tx_hash(hash: &str) -> bool {
    hash.len() == 66
        && hash.starts_with("0x")
        && hash
            .chars()
            .skip(2)
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
}

fn is_valid_evm_address(address: &str) -> bool {
    address.len() == 42
        && address.starts_with("0x")
        && address
            .chars()
            .skip(2)
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::domain::policy::{PolicyDecision, PolicyExplain};

    use super::{
        build_signed_payload, is_valid_tx_hash, validate_preflight, SignedPayload, TxFinalityStatus,
    };
    use crate::domain::request::{AgentWalletRequest, RequestIntent, RequestStatus};

    fn sample_request() -> AgentWalletRequest {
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
            status: RequestStatus::Approved,
            policy_decision: PolicyDecision::AutoApprove,
            policy_explain: PolicyExplain {
                decision: PolicyDecision::AutoApprove,
                matched_rules: vec![],
                failed_conditions: vec![],
                reason_code: "policy_rule_allow::allow".to_string(),
            },
            signed_payload: None,
            tx_hash: None,
            terminal_block_number: None,
            terminal_reason: None,
            spend_hold_released_at_ns: None,
            x402_payment: None,
            created_at_ns: 10,
            updated_at_ns: 10,
        }
    }

    #[test]
    fn preflight_rejects_invalid_method_and_amount() {
        let invalid_method = RequestIntent {
            method: "eth_call".to_string(),
            to: "0x1111111111111111111111111111111111111111".to_string(),
            amount: 1,
        };
        assert!(validate_preflight(&invalid_method).is_err());

        let invalid_amount = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            to: "0x1111111111111111111111111111111111111111".to_string(),
            amount: 0,
        };
        assert!(validate_preflight(&invalid_amount).is_err());
    }

    #[test]
    fn signed_payload_is_deterministic() {
        let first = build_signed_payload(&sample_request());
        let second = build_signed_payload(&sample_request());

        assert_eq!(first, second);
        assert!(matches!(
            TxFinalityStatus::Confirmed,
            TxFinalityStatus::Confirmed
        ));
        let SignedPayload { signature_hex, .. } = first;
        assert!(signature_hex.starts_with("0x"));
    }

    #[test]
    fn tx_hash_shape_validation_is_strict() {
        assert!(is_valid_tx_hash(
            "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        ));
        assert!(!is_valid_tx_hash(
            "0xAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        ));
        assert!(!is_valid_tx_hash("0x1234"));
    }
}

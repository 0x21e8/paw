use candid::CandidType;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::domain::audit::ReasonCode;
use crate::domain::request::{AgentWalletRequest, EvmIntent, RequestIntent, RequestStatus};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxContext {
    pub method: String,
    pub chain_id: u64,
    pub to: Option<String>,
    pub token: Option<String>,
    pub amount: Option<u128>,
    pub selector: Option<String>,
}

pub fn validate_preflight(intent: &RequestIntent) -> Result<(), PreflightError> {
    let context = extract_tx_context(intent)?;

    match &intent.evm {
        EvmIntent::Transfer { .. } | EvmIntent::Approve { .. } => {
            if context.amount.unwrap_or(0) == 0 {
                return Err(PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_AMOUNT.to_string(),
                    message: "amount must be greater than zero".to_string(),
                });
            }
        }
        EvmIntent::ContractCall { .. } => {}
    }

    Ok(())
}

pub fn extract_tx_context(intent: &RequestIntent) -> Result<TxContext, PreflightError> {
    if intent.method != "eth_sendTransaction" {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_UNSUPPORTED_METHOD.to_string(),
            message: "unsupported method for signing preflight".to_string(),
        });
    }

    match &intent.evm {
        EvmIntent::Transfer { token, to, amount } => Ok(TxContext {
            method: intent.method.clone(),
            chain_id: intent.chain_id,
            to: Some(normalize_address(to).map_err(|message| PreflightError {
                reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                message,
            })?),
            token: token
                .as_ref()
                .map(|value| normalize_address(value))
                .transpose()
                .map_err(|message| PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                })?,
            amount: Some(parse_amount(amount)?),
            selector: None,
        }),
        EvmIntent::Approve {
            token,
            spender,
            amount,
        } => Ok(TxContext {
            method: intent.method.clone(),
            chain_id: intent.chain_id,
            to: Some(
                normalize_address(spender).map_err(|message| PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                })?,
            ),
            token: Some(normalize_address(token).map_err(|message| PreflightError {
                reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                message,
            })?),
            amount: Some(parse_amount(amount)?),
            selector: Some("0x095ea7b3".to_string()),
        }),
        EvmIntent::ContractCall {
            to,
            calldata,
            value,
        } => {
            let selector = extract_selector(calldata)?;
            let amount = value.as_ref().map(|raw| parse_amount(raw)).transpose()?;
            Ok(TxContext {
                method: intent.method.clone(),
                chain_id: intent.chain_id,
                to: Some(normalize_address(to).map_err(|message| PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                })?),
                token: None,
                amount,
                selector: Some(selector),
            })
        }
    }
}

pub fn build_signed_payload_canonical_payload(request: &AgentWalletRequest) -> String {
    let to = request
        .intent
        .target_for_canonical_payload()
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();

    format!(
        "request_id={}|chain={}|method={}|to={}|amount={}|created_at_ns={}",
        request.id,
        request.intent.chain_ref(),
        request.intent.method,
        to,
        request.intent.amount_for_canonical_payload(),
        request.created_at_ns
    )
}

pub fn hash_message_sha256(message: &str) -> [u8; 32] {
    let digest = Sha256::digest(message.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_slice());
    out
}

pub fn hex_encode(bytes: &[u8]) -> String {
    hex_bytes(bytes)
}

pub fn is_valid_tx_hash(hash: &str) -> bool {
    hash.len() == 66
        && hash.starts_with("0x")
        && hash
            .chars()
            .skip(2)
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
}

fn parse_amount(raw: &str) -> Result<u128, PreflightError> {
    raw.parse::<u128>().map_err(|_| PreflightError {
        reason_code: ReasonCode::PREFLIGHT_INVALID_AMOUNT.to_string(),
        message: "amount must be a base-10 unsigned integer string".to_string(),
    })
}

fn extract_selector(calldata: &str) -> Result<String, PreflightError> {
    if calldata.len() < 10 || !calldata.starts_with("0x") {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_INVALID_CALLDATA.to_string(),
            message: "invalid calldata format".to_string(),
        });
    }

    if !calldata
        .chars()
        .skip(2)
        .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
    {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_INVALID_CALLDATA.to_string(),
            message: "invalid calldata format".to_string(),
        });
    }

    Ok(calldata[..10].to_string())
}

fn normalize_address(address: &str) -> Result<String, String> {
    if address.len() != 42 || !address.starts_with("0x") {
        return Err("invalid recipient address".to_string());
    }

    if !address
        .chars()
        .skip(2)
        .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
    {
        return Err("invalid recipient address".to_string());
    }

    Ok(address.to_ascii_lowercase())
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
        build_signed_payload_canonical_payload, extract_tx_context, hash_message_sha256,
        is_valid_tx_hash, validate_preflight, EvmIntent, TxFinalityStatus,
    };
    use crate::domain::request::{AgentWalletRequest, RequestIntent, RequestStatus};

    fn sample_request() -> AgentWalletRequest {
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
            status: RequestStatus::Approved,
            policy_decision: PolicyDecision::AutoApprove,
            policy_explain: PolicyExplain {
                decision: PolicyDecision::AutoApprove,
                matched_rules: vec![],
                failed_conditions: vec![],
                reason_code: "policy_allow::matched".to_string(),
                evaluated_policies: vec!["pol-1".to_string()],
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
            chain_id: 8453,
            evm: EvmIntent::Transfer {
                token: None,
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount: "1".to_string(),
            },
        };
        assert!(validate_preflight(&invalid_method).is_err());

        let invalid_amount = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::Transfer {
                token: None,
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount: "0".to_string(),
            },
        };
        assert!(validate_preflight(&invalid_amount).is_err());
    }

    #[test]
    fn extract_tx_context_covers_transfer_approve_and_contract_call() {
        let transfer = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::Transfer {
                token: Some("0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string()),
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount: "25".to_string(),
            },
        };
        let transfer_ctx = extract_tx_context(&transfer).expect("transfer should parse");
        assert_eq!(transfer_ctx.amount, Some(25));
        assert_eq!(
            transfer_ctx.token,
            Some("0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string())
        );

        let approve = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::Approve {
                token: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string(),
                spender: "0x2222222222222222222222222222222222222222".to_string(),
                amount: "44".to_string(),
            },
        };
        let approve_ctx = extract_tx_context(&approve).expect("approve should parse");
        assert_eq!(approve_ctx.amount, Some(44));
        assert_eq!(approve_ctx.selector, Some("0x095ea7b3".to_string()));

        let contract_call = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::ContractCall {
                to: "0x3333333333333333333333333333333333333333".to_string(),
                calldata:
                    "0xa9059cbb0000000000000000000000001111111111111111111111111111111111111111"
                        .to_string(),
                value: Some("9".to_string()),
            },
        };
        let contract_ctx = extract_tx_context(&contract_call).expect("contract call should parse");
        assert_eq!(contract_ctx.selector, Some("0xa9059cbb".to_string()));
        assert_eq!(contract_ctx.amount, Some(9));
    }

    #[test]
    fn extraction_rejects_invalid_amount_encoding() {
        let invalid_amount = RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::Transfer {
                token: None,
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount: "1O0".to_string(),
            },
        };

        let err = extract_tx_context(&invalid_amount).expect_err("amount parse should fail");
        assert_eq!(err.reason_code, "preflight_invalid_amount");
    }

    #[test]
    fn canonical_payload_and_hash_are_deterministic() {
        let first = build_signed_payload_canonical_payload(&sample_request());
        let second = build_signed_payload_canonical_payload(&sample_request());

        assert_eq!(first, second);
        let first_hash = hash_message_sha256(&first);
        let second_hash = hash_message_sha256(&second);
        assert_eq!(first_hash, second_hash);
        assert_eq!(first_hash.len(), 32);
        assert!(matches!(
            TxFinalityStatus::Confirmed,
            TxFinalityStatus::Confirmed
        ));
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

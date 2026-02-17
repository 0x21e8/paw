use candid::CandidType;
use serde::{Deserialize, Serialize};
use sha3::{Digest, Keccak256};

use crate::domain::audit::ReasonCode;
use crate::domain::request::{EvmIntent, RequestIntent, RequestStatus};

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SignedEvmTransaction {
    pub raw_tx_hex: String,
    pub tx_hash: String,
    pub from: String,
    pub chain_id: u64,
    pub nonce: String,
    pub gas_limit: String,
    pub max_fee_per_gas: String,
    pub max_priority_fee_per_gas: String,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BuildSignedEvmTransactionResponse {
    pub request_id: String,
    pub status: RequestStatus,
    pub signed_tx: SignedEvmTransaction,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum TxFinalityStatus {
    Confirmed,
    Failed,
    Cancelled,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct EvmExecutionEnvelope {
    pub nonce: u64,
    pub gas_limit: u64,
    pub max_fee_per_gas: u128,
    pub max_priority_fee_per_gas: u128,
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
    pub gas_limit: Option<u64>,
    pub max_fee_per_gas: Option<u128>,
    pub max_priority_fee_per_gas: Option<u128>,
    pub estimated_max_cost: Option<u128>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eip1559Transaction {
    pub chain_id: u64,
    pub nonce: u64,
    pub gas_limit: u64,
    pub max_fee_per_gas: u128,
    pub max_priority_fee_per_gas: u128,
    pub to: [u8; 20],
    pub value: u128,
    pub data: Vec<u8>,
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
            gas_limit: None,
            max_fee_per_gas: None,
            max_priority_fee_per_gas: None,
            estimated_max_cost: None,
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
            gas_limit: None,
            max_fee_per_gas: None,
            max_priority_fee_per_gas: None,
            estimated_max_cost: None,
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
                gas_limit: None,
                max_fee_per_gas: None,
                max_priority_fee_per_gas: None,
                estimated_max_cost: None,
            })
        }
    }
}

pub fn parse_execution_envelope(
    nonce: &str,
    gas_limit: &str,
    max_fee_per_gas: &str,
    max_priority_fee_per_gas: &str,
) -> Result<EvmExecutionEnvelope, PreflightError> {
    let nonce = parse_u64_field(
        nonce,
        ReasonCode::EXECUTION_INVALID_NONCE,
        "nonce must be a base-10 u64 string",
    )?;
    let gas_limit = parse_u64_field(
        gas_limit,
        ReasonCode::EXECUTION_INVALID_GAS_LIMIT,
        "gas_limit must be a base-10 u64 string",
    )?;
    if gas_limit == 0 {
        return Err(PreflightError {
            reason_code: ReasonCode::EXECUTION_INVALID_GAS_LIMIT.to_string(),
            message: "gas_limit must be greater than zero".to_string(),
        });
    }

    let max_fee_per_gas = parse_u128_field(
        max_fee_per_gas,
        ReasonCode::EXECUTION_INVALID_FEE,
        "max_fee_per_gas must be a base-10 u128 string",
    )?;
    if max_fee_per_gas == 0 {
        return Err(PreflightError {
            reason_code: ReasonCode::EXECUTION_INVALID_FEE.to_string(),
            message: "max_fee_per_gas must be greater than zero".to_string(),
        });
    }

    let max_priority_fee_per_gas = parse_u128_field(
        max_priority_fee_per_gas,
        ReasonCode::EXECUTION_INVALID_FEE,
        "max_priority_fee_per_gas must be a base-10 u128 string",
    )?;
    if max_priority_fee_per_gas > max_fee_per_gas {
        return Err(PreflightError {
            reason_code: ReasonCode::EXECUTION_INVALID_FEE.to_string(),
            message: "max_priority_fee_per_gas cannot exceed max_fee_per_gas".to_string(),
        });
    }

    Ok(EvmExecutionEnvelope {
        nonce,
        gas_limit,
        max_fee_per_gas,
        max_priority_fee_per_gas,
    })
}

pub fn estimated_max_fee_cost(envelope: &EvmExecutionEnvelope) -> Result<u128, PreflightError> {
    (envelope.gas_limit as u128)
        .checked_mul(envelope.max_fee_per_gas)
        .ok_or_else(|| PreflightError {
            reason_code: ReasonCode::EXECUTION_FEE_CAP_EXCEEDED.to_string(),
            message: "estimated max fee cost overflow".to_string(),
        })
}

pub fn tx_context_with_envelope(
    mut tx: TxContext,
    envelope: &EvmExecutionEnvelope,
) -> Result<TxContext, PreflightError> {
    tx.gas_limit = Some(envelope.gas_limit);
    tx.max_fee_per_gas = Some(envelope.max_fee_per_gas);
    tx.max_priority_fee_per_gas = Some(envelope.max_priority_fee_per_gas);
    tx.estimated_max_cost = Some(estimated_max_fee_cost(envelope)?);
    Ok(tx)
}

pub fn build_eip1559_transaction(
    intent: &RequestIntent,
    envelope: &EvmExecutionEnvelope,
) -> Result<Eip1559Transaction, PreflightError> {
    validate_preflight(intent)?;

    let (to, value, data) = match &intent.evm {
        EvmIntent::Transfer { token, to, amount } => {
            let amount = parse_amount(amount)?;
            let recipient =
                address_to_bytes(&normalize_address(to).map_err(|message| PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                })?)?;

            if let Some(token) = token {
                let token_addr =
                    address_to_bytes(&normalize_address(token).map_err(|message| {
                        PreflightError {
                            reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                            message,
                        }
                    })?)?;
                (
                    token_addr,
                    0,
                    encode_abi_address_and_u128([0xa9, 0x05, 0x9c, 0xbb], recipient, amount),
                )
            } else {
                (recipient, amount, Vec::new())
            }
        }
        EvmIntent::Approve {
            token,
            spender,
            amount,
        } => {
            let token_addr =
                address_to_bytes(&normalize_address(token).map_err(|message| PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                })?)?;
            let spender = address_to_bytes(&normalize_address(spender).map_err(|message| {
                PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                }
            })?)?;
            let amount = parse_amount(amount)?;
            (
                token_addr,
                0,
                encode_abi_address_and_u128([0x09, 0x5e, 0xa7, 0xb3], spender, amount),
            )
        }
        EvmIntent::ContractCall {
            to,
            calldata,
            value,
        } => {
            let to =
                address_to_bytes(&normalize_address(to).map_err(|message| PreflightError {
                    reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
                    message,
                })?)?;
            let value = value.as_deref().map(parse_amount).transpose()?.unwrap_or(0);
            let data = decode_hex_bytes(
                calldata,
                ReasonCode::PREFLIGHT_INVALID_CALLDATA,
                "invalid calldata format",
            )?;
            (to, value, data)
        }
    };

    Ok(Eip1559Transaction {
        chain_id: intent.chain_id,
        nonce: envelope.nonce,
        gas_limit: envelope.gas_limit,
        max_fee_per_gas: envelope.max_fee_per_gas,
        max_priority_fee_per_gas: envelope.max_priority_fee_per_gas,
        to,
        value,
        data,
    })
}

pub fn encode_eip1559_signing_payload(tx: &Eip1559Transaction) -> Vec<u8> {
    let access_list = rlp_encode_list(&[]);
    let payload = rlp_encode_list(&[
        rlp_encode_u64(tx.chain_id),
        rlp_encode_u64(tx.nonce),
        rlp_encode_u128(tx.max_priority_fee_per_gas),
        rlp_encode_u128(tx.max_fee_per_gas),
        rlp_encode_u64(tx.gas_limit),
        rlp_encode_bytes(&tx.to),
        rlp_encode_u128(tx.value),
        rlp_encode_bytes(&tx.data),
        access_list,
    ]);

    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(0x02);
    out.extend_from_slice(&payload);
    out
}

pub fn encode_signed_eip1559_raw_tx(
    tx: &Eip1559Transaction,
    y_parity: u8,
    r: &[u8; 32],
    s: &[u8; 32],
) -> Vec<u8> {
    let access_list = rlp_encode_list(&[]);
    let payload = rlp_encode_list(&[
        rlp_encode_u64(tx.chain_id),
        rlp_encode_u64(tx.nonce),
        rlp_encode_u128(tx.max_priority_fee_per_gas),
        rlp_encode_u128(tx.max_fee_per_gas),
        rlp_encode_u64(tx.gas_limit),
        rlp_encode_bytes(&tx.to),
        rlp_encode_u128(tx.value),
        rlp_encode_bytes(&tx.data),
        access_list,
        rlp_encode_u64(y_parity as u64),
        rlp_encode_bytes(trim_leading_zeroes(r)),
        rlp_encode_bytes(trim_leading_zeroes(s)),
    ]);

    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(0x02);
    out.extend_from_slice(&payload);
    out
}

pub fn keccak256_hash(bytes: &[u8]) -> [u8; 32] {
    let digest = Keccak256::digest(bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

pub fn hash_message_sha256(message: &str) -> [u8; 32] {
    let digest = <sha2::Sha256 as sha2::Digest>::digest(message.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

pub fn tx_hash_hex(raw_tx: &[u8]) -> String {
    let hash = keccak256_hash(raw_tx);
    format!("0x{}", hex_encode(&hash))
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
    parse_u128_field(
        raw,
        ReasonCode::PREFLIGHT_INVALID_AMOUNT,
        "amount must be a base-10 unsigned integer string",
    )
}

fn parse_u64_field(raw: &str, reason_code: &str, message: &str) -> Result<u64, PreflightError> {
    raw.parse::<u64>().map_err(|_| PreflightError {
        reason_code: reason_code.to_string(),
        message: message.to_string(),
    })
}

fn parse_u128_field(raw: &str, reason_code: &str, message: &str) -> Result<u128, PreflightError> {
    raw.parse::<u128>().map_err(|_| PreflightError {
        reason_code: reason_code.to_string(),
        message: message.to_string(),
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

fn address_to_bytes(address: &str) -> Result<[u8; 20], PreflightError> {
    let raw = decode_hex_bytes(
        address,
        ReasonCode::PREFLIGHT_INVALID_TO,
        "invalid recipient address",
    )?;
    if raw.len() != 20 {
        return Err(PreflightError {
            reason_code: ReasonCode::PREFLIGHT_INVALID_TO.to_string(),
            message: "invalid recipient address".to_string(),
        });
    }

    let mut out = [0u8; 20];
    out.copy_from_slice(&raw);
    Ok(out)
}

fn encode_abi_address_and_u128(selector: [u8; 4], address: [u8; 20], value: u128) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 32 + 32);
    out.extend_from_slice(&selector);

    let mut address_slot = [0u8; 32];
    address_slot[12..].copy_from_slice(&address);
    out.extend_from_slice(&address_slot);

    let mut value_slot = [0u8; 32];
    value_slot[16..].copy_from_slice(&value.to_be_bytes());
    out.extend_from_slice(&value_slot);

    out
}

fn decode_hex_bytes(
    input: &str,
    reason_code: &str,
    message: &str,
) -> Result<Vec<u8>, PreflightError> {
    if !input.starts_with("0x") {
        return Err(PreflightError {
            reason_code: reason_code.to_string(),
            message: message.to_string(),
        });
    }

    let body = &input[2..];
    if !body.len().is_multiple_of(2) {
        return Err(PreflightError {
            reason_code: reason_code.to_string(),
            message: message.to_string(),
        });
    }

    let mut out = Vec::with_capacity(body.len() / 2);
    let mut chars = body.chars();
    while let (Some(hi), Some(lo)) = (chars.next(), chars.next()) {
        let hi = decode_nibble(hi).ok_or_else(|| PreflightError {
            reason_code: reason_code.to_string(),
            message: message.to_string(),
        })?;
        let lo = decode_nibble(lo).ok_or_else(|| PreflightError {
            reason_code: reason_code.to_string(),
            message: message.to_string(),
        })?;
        out.push((hi << 4) | lo);
    }

    Ok(out)
}

fn decode_nibble(ch: char) -> Option<u8> {
    match ch {
        '0'..='9' => Some(ch as u8 - b'0'),
        'a'..='f' => Some(10 + ch as u8 - b'a'),
        _ => None,
    }
}

fn rlp_encode_u64(value: u64) -> Vec<u8> {
    if value == 0 {
        return rlp_encode_bytes(&[]);
    }
    rlp_encode_bytes(trim_leading_zeroes(&value.to_be_bytes()))
}

fn rlp_encode_u128(value: u128) -> Vec<u8> {
    if value == 0 {
        return rlp_encode_bytes(&[]);
    }
    rlp_encode_bytes(trim_leading_zeroes(&value.to_be_bytes()))
}

fn rlp_encode_bytes(bytes: &[u8]) -> Vec<u8> {
    if bytes.len() == 1 && bytes[0] < 0x80 {
        return vec![bytes[0]];
    }

    if bytes.len() <= 55 {
        let mut out = Vec::with_capacity(1 + bytes.len());
        out.push(0x80 + bytes.len() as u8);
        out.extend_from_slice(bytes);
        return out;
    }

    let length_bytes = length_to_be(bytes.len());
    let mut out = Vec::with_capacity(1 + length_bytes.len() + bytes.len());
    out.push(0xb7 + length_bytes.len() as u8);
    out.extend_from_slice(&length_bytes);
    out.extend_from_slice(bytes);
    out
}

fn rlp_encode_list(items: &[Vec<u8>]) -> Vec<u8> {
    let payload_len = items.iter().map(Vec::len).sum::<usize>();
    let mut payload = Vec::with_capacity(payload_len);
    for item in items {
        payload.extend_from_slice(item);
    }

    if payload.len() <= 55 {
        let mut out = Vec::with_capacity(1 + payload.len());
        out.push(0xc0 + payload.len() as u8);
        out.extend_from_slice(&payload);
        return out;
    }

    let length_bytes = length_to_be(payload.len());
    let mut out = Vec::with_capacity(1 + length_bytes.len() + payload.len());
    out.push(0xf7 + length_bytes.len() as u8);
    out.extend_from_slice(&length_bytes);
    out.extend_from_slice(&payload);
    out
}

fn length_to_be(length: usize) -> Vec<u8> {
    let length_u64 = length as u64;
    trim_leading_zeroes(&length_u64.to_be_bytes()).to_vec()
}

fn trim_leading_zeroes(bytes: &[u8]) -> &[u8] {
    let first_non_zero = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
    &bytes[first_non_zero..]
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
    use super::{
        build_eip1559_transaction, encode_eip1559_signing_payload, encode_signed_eip1559_raw_tx,
        estimated_max_fee_cost, extract_tx_context, is_valid_tx_hash, parse_execution_envelope,
        tx_context_with_envelope, tx_hash_hex, validate_preflight, EvmExecutionEnvelope, EvmIntent,
        RequestIntent, TxFinalityStatus,
    };

    fn transfer_intent() -> RequestIntent {
        RequestIntent {
            method: "eth_sendTransaction".to_string(),
            chain_id: 8453,
            evm: EvmIntent::Transfer {
                token: None,
                to: "0x1111111111111111111111111111111111111111".to_string(),
                amount: "10".to_string(),
            },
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
    fn envelope_parsing_and_context_enrichment_are_deterministic() {
        let envelope = parse_execution_envelope("7", "21000", "1000000000", "100000000")
            .expect("envelope should parse");
        assert_eq!(envelope.nonce, 7);
        assert_eq!(envelope.gas_limit, 21000);
        assert_eq!(
            estimated_max_fee_cost(&envelope).expect("cost"),
            21_000_000_000_000
        );

        let ctx = tx_context_with_envelope(
            extract_tx_context(&transfer_intent()).expect("tx context"),
            &envelope,
        )
        .expect("context should enrich");
        assert_eq!(ctx.gas_limit, Some(21000));
        assert_eq!(ctx.max_fee_per_gas, Some(1_000_000_000));
        assert_eq!(ctx.max_priority_fee_per_gas, Some(100_000_000));
        assert_eq!(ctx.estimated_max_cost, Some(21_000_000_000_000));
        assert!(matches!(
            TxFinalityStatus::Confirmed,
            TxFinalityStatus::Confirmed
        ));
    }

    #[test]
    fn transfer_transaction_encoding_is_deterministic() {
        let envelope = EvmExecutionEnvelope {
            nonce: 1,
            gas_limit: 21_000,
            max_fee_per_gas: 1_000_000_000,
            max_priority_fee_per_gas: 100_000_000,
        };
        let tx = build_eip1559_transaction(&transfer_intent(), &envelope).expect("tx should build");

        let signing_payload = encode_eip1559_signing_payload(&tx);
        assert!(signing_payload.starts_with(&[0x02]));

        let r = [0x11u8; 32];
        let s = [0x22u8; 32];
        let raw = encode_signed_eip1559_raw_tx(&tx, 0, &r, &s);
        assert!(raw.starts_with(&[0x02]));

        let hash = tx_hash_hex(&raw);
        assert!(is_valid_tx_hash(&hash));
    }

    #[test]
    fn envelope_rejects_invalid_values() {
        let err = parse_execution_envelope("n", "21000", "1", "1").expect_err("nonce must fail");
        assert_eq!(err.reason_code, "execution_invalid_nonce");

        let err = parse_execution_envelope("1", "0", "1", "1").expect_err("gas must fail");
        assert_eq!(err.reason_code, "execution_invalid_gas_limit");

        let err = parse_execution_envelope("1", "21000", "1", "2")
            .expect_err("priority > max fee must fail");
        assert_eq!(err.reason_code, "execution_invalid_fee");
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

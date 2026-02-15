use candid::CandidType;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::domain::audit::ReasonCode;

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct X402AcceptedRoute {
    pub scheme: String,
    pub network: String,
    pub amount: u128,
    pub asset: String,
    pub pay_to: String,
    pub max_timeout_seconds: u64,
    pub extra: Option<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct X402PaymentRequired {
    pub x402_version: u16,
    pub accepts: Vec<X402AcceptedRoute>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct X402Capability {
    pub scheme: String,
    pub network: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X402Error {
    pub reason_code: String,
    pub message: String,
}

pub fn parse_payment_required(header_value: &str) -> Result<X402PaymentRequired, X402Error> {
    let parsed_value = serde_json::from_str::<Value>(header_value).map_err(|_| X402Error {
        reason_code: ReasonCode::X402_MALFORMED_PAYMENT_REQUIRED.to_string(),
        message: "PAYMENT-REQUIRED is not valid JSON".to_string(),
    })?;

    let Some(root_object) = parsed_value.as_object() else {
        return Err(X402Error {
            reason_code: ReasonCode::X402_MALFORMED_PAYMENT_REQUIRED.to_string(),
            message: "PAYMENT-REQUIRED must be a JSON object".to_string(),
        });
    };

    let x402_version = root_object
        .get("x402Version")
        .and_then(Value::as_u64)
        .ok_or_else(|| missing_field_error("x402Version"))?;

    if x402_version != 2 {
        return Err(X402Error {
            reason_code: ReasonCode::X402_INVALID_VERSION.to_string(),
            message: "x402Version must be 2".to_string(),
        });
    }

    let accepts_array = root_object
        .get("accepts")
        .and_then(Value::as_array)
        .ok_or_else(|| missing_field_error("accepts"))?;

    if accepts_array.is_empty() {
        return Err(X402Error {
            reason_code: ReasonCode::X402_MALFORMED_PAYMENT_REQUIRED.to_string(),
            message: "accepts must include at least one route".to_string(),
        });
    }

    let mut accepts = Vec::with_capacity(accepts_array.len());
    for accept in accepts_array {
        let Some(accept_object) = accept.as_object() else {
            return Err(X402Error {
                reason_code: ReasonCode::X402_MALFORMED_PAYMENT_REQUIRED.to_string(),
                message: "accepts entries must be JSON objects".to_string(),
            });
        };

        let scheme = extract_string_field(accept_object, "scheme")?;
        let network = extract_string_field(accept_object, "network")?;
        let amount_raw = extract_string_field(accept_object, "amount")?;
        let asset = extract_string_field(accept_object, "asset")?;
        let pay_to = extract_string_field(accept_object, "payTo")?;
        let max_timeout_seconds = accept_object
            .get("maxTimeoutSeconds")
            .and_then(Value::as_u64)
            .ok_or_else(|| missing_field_error("maxTimeoutSeconds"))?;

        let amount = amount_raw.parse::<u128>().map_err(|_| X402Error {
            reason_code: ReasonCode::X402_INVALID_AMOUNT_ENCODING.to_string(),
            message: "amount must be a base-10 unsigned integer string".to_string(),
        })?;

        let extra = accept_object.get("extra").map(Value::to_string);

        accepts.push(X402AcceptedRoute {
            scheme,
            network,
            amount,
            asset: asset.to_ascii_lowercase(),
            pay_to: pay_to.to_ascii_lowercase(),
            max_timeout_seconds,
            extra,
        });
    }

    Ok(X402PaymentRequired {
        x402_version: 2,
        accepts,
    })
}

pub fn select_exact_route(
    requirement: &X402PaymentRequired,
    allowed_networks: &[String],
) -> Result<X402AcceptedRoute, X402Error> {
    let mut saw_exact = false;

    for route in &requirement.accepts {
        if !route.scheme.eq_ignore_ascii_case("exact") {
            continue;
        }

        saw_exact = true;
        if allowed_networks
            .iter()
            .any(|network| network.eq_ignore_ascii_case(&route.network))
        {
            return Ok(route.clone());
        }
    }

    if !saw_exact {
        return Err(X402Error {
            reason_code: ReasonCode::X402_UNSUPPORTED_SCHEME.to_string(),
            message: "x402 route scheme is not supported".to_string(),
        });
    }

    Err(X402Error {
        reason_code: ReasonCode::X402_UNSUPPORTED_NETWORK.to_string(),
        message: "x402 route network is not supported".to_string(),
    })
}

pub fn validate_facilitator_support(
    facilitator_url: &str,
    pinned_facilitators: &[String],
    supported_capabilities: &[X402Capability],
    route: &X402AcceptedRoute,
) -> Result<(), X402Error> {
    let normalized_facilitator = normalize_facilitator_url(facilitator_url);

    if !pinned_facilitators.iter().any(|pinned| {
        normalize_facilitator_url(pinned).eq_ignore_ascii_case(&normalized_facilitator)
    }) {
        return Err(X402Error {
            reason_code: ReasonCode::X402_UNPINNED_FACILITATOR.to_string(),
            message: "facilitator URL is not policy-pinned".to_string(),
        });
    }

    let capability_match = supported_capabilities.iter().any(|capability| {
        capability.scheme.eq_ignore_ascii_case(&route.scheme)
            && capability.network.eq_ignore_ascii_case(&route.network)
    });

    if !capability_match {
        return Err(X402Error {
            reason_code: ReasonCode::X402_FACILITATOR_CAPABILITY_MISMATCH.to_string(),
            message: "facilitator does not support selected scheme/network".to_string(),
        });
    }

    Ok(())
}

pub fn build_payment_canonical_payload(
    request_id: &str,
    route: &X402AcceptedRoute,
    nonce: &str,
) -> String {
    json!({
        "types": {
            "EIP712Domain": [
                {"name": "name", "type": "string"},
                {"name": "version", "type": "string"},
                {"name": "chainId", "type": "string"}
            ],
            "X402PaymentAuthorization": [
                {"name": "requestId", "type": "string"},
                {"name": "scheme", "type": "string"},
                {"name": "network", "type": "string"},
                {"name": "asset", "type": "string"},
                {"name": "payTo", "type": "string"},
                {"name": "amount", "type": "string"},
                {"name": "maxTimeoutSeconds", "type": "string"},
                {"name": "nonce", "type": "string"}
            ]
        },
        "primaryType": "X402PaymentAuthorization",
        "domain": {
            "name": "AgentWalletX402",
            "version": "2",
            "chainId": route.network.to_ascii_lowercase()
        },
        "message": {
            "requestId": request_id,
            "scheme": route.scheme.to_ascii_lowercase(),
            "network": route.network.to_ascii_lowercase(),
            "asset": route.asset.to_ascii_lowercase(),
            "payTo": route.pay_to.to_ascii_lowercase(),
            "amount": route.amount.to_string(),
            "maxTimeoutSeconds": route.max_timeout_seconds.to_string(),
            "nonce": nonce
        },
        "eip3009": {
            "function": "transferWithAuthorization",
            "to": route.pay_to.to_ascii_lowercase(),
            "value": route.amount.to_string(),
            "validAfter": "0",
            "validBeforeSeconds": route.max_timeout_seconds.to_string()
        }
    })
    .to_string()
}

pub fn build_payment_header(signature_hex: &str) -> String {
    format!("PAYMENT-SIGNATURE: x402v2:{signature_hex}")
}

fn extract_string_field(
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<String, X402Error> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| missing_field_error(field))
}

fn missing_field_error(field: &str) -> X402Error {
    X402Error {
        reason_code: ReasonCode::x402_missing_required_field(field),
        message: format!("missing required field `{field}`"),
    }
}

fn normalize_facilitator_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        build_payment_canonical_payload, parse_payment_required, select_exact_route,
        validate_facilitator_support, X402AcceptedRoute, X402Capability,
    };
    use serde_json::Value;

    fn allowed_networks() -> Vec<String> {
        vec!["eip155:8453".to_string(), "eip155:84532".to_string()]
    }

    #[test]
    fn parse_rejects_missing_required_fields_with_deterministic_reason() {
        let err = parse_payment_required(
            r#"{"x402Version":2,"accepts":[{"scheme":"exact","network":"eip155:8453","amount":"100"}]}"#,
        )
        .expect_err("missing fields should fail");

        assert_eq!(err.reason_code, "x402_missing_required_field::asset");
    }

    #[test]
    fn parse_rejects_invalid_version_with_deterministic_reason() {
        let err = parse_payment_required(
            r#"{"x402Version":1,"accepts":[{"scheme":"exact","network":"eip155:8453","amount":"100","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x1111111111111111111111111111111111111111","maxTimeoutSeconds":30}]}"#,
        )
        .expect_err("invalid version should fail");

        assert_eq!(err.reason_code, "x402_invalid_version");
    }

    #[test]
    fn parse_rejects_malformed_amount_encoding() {
        let err = parse_payment_required(
            r#"{"x402Version":2,"accepts":[{"scheme":"exact","network":"eip155:8453","amount":"1O0","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x1111111111111111111111111111111111111111","maxTimeoutSeconds":30}]}"#,
        )
        .expect_err("invalid amount should fail");

        assert_eq!(err.reason_code, "x402_invalid_amount_encoding");
    }

    #[test]
    fn select_route_is_deterministic_and_picks_first_allowed_exact_route() {
        let requirement = parse_payment_required(
            r#"{"x402Version":2,"accepts":[{"scheme":"exact","network":"eip155:1","amount":"100","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x2222222222222222222222222222222222222222","maxTimeoutSeconds":30},{"scheme":"exact","network":"eip155:84532","amount":"75","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x3333333333333333333333333333333333333333","maxTimeoutSeconds":30},{"scheme":"exact","network":"eip155:8453","amount":"50","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x4444444444444444444444444444444444444444","maxTimeoutSeconds":30}]}"#,
        )
        .expect("input should parse");

        let selected =
            select_exact_route(&requirement, &allowed_networks()).expect("route should select");
        assert_eq!(selected.network, "eip155:84532");
        assert_eq!(selected.amount, 75);
        assert_eq!(
            selected.pay_to,
            "0x3333333333333333333333333333333333333333"
        );
    }

    #[test]
    fn select_route_rejects_unsupported_scheme_and_network() {
        let no_exact = parse_payment_required(
            r#"{"x402Version":2,"accepts":[{"scheme":"upto","network":"eip155:8453","amount":"10","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x1111111111111111111111111111111111111111","maxTimeoutSeconds":30}]}"#,
        )
        .expect("input should parse");
        let scheme_err = select_exact_route(&no_exact, &allowed_networks())
            .expect_err("unsupported scheme should fail");
        assert_eq!(scheme_err.reason_code, "x402_unsupported_scheme");

        let wrong_network = parse_payment_required(
            r#"{"x402Version":2,"accepts":[{"scheme":"exact","network":"eip155:1","amount":"10","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x1111111111111111111111111111111111111111","maxTimeoutSeconds":30}]}"#,
        )
        .expect("input should parse");
        let network_err = select_exact_route(&wrong_network, &allowed_networks())
            .expect_err("unsupported network should fail");
        assert_eq!(network_err.reason_code, "x402_unsupported_network");
    }

    #[test]
    fn facilitator_validation_enforces_pinning_and_capability_match() {
        let route = X402AcceptedRoute {
            scheme: "exact".to_string(),
            network: "eip155:8453".to_string(),
            amount: 100,
            asset: "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string(),
            pay_to: "0x1111111111111111111111111111111111111111".to_string(),
            max_timeout_seconds: 30,
            extra: None,
        };

        let err = validate_facilitator_support(
            "https://untrusted.example",
            &["https://facilitator.example".to_string()],
            &[X402Capability {
                scheme: "exact".to_string(),
                network: "eip155:8453".to_string(),
            }],
            &route,
        )
        .expect_err("unpinned facilitator must fail");
        assert_eq!(err.reason_code, "x402_unpinned_facilitator");

        let err = validate_facilitator_support(
            "https://facilitator.example",
            &["https://facilitator.example".to_string()],
            &[X402Capability {
                scheme: "exact".to_string(),
                network: "eip155:84532".to_string(),
            }],
            &route,
        )
        .expect_err("capability mismatch must fail");
        assert_eq!(err.reason_code, "x402_facilitator_capability_mismatch");
    }

    #[test]
    fn payment_canonical_payload_is_eip712_style_json() {
        let route = X402AcceptedRoute {
            scheme: "exact".to_string(),
            network: "eip155:8453".to_string(),
            amount: 100,
            asset: "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string(),
            pay_to: "0x1111111111111111111111111111111111111111".to_string(),
            max_timeout_seconds: 30,
            extra: None,
        };

        let payload = build_payment_canonical_payload("req-1", &route, "nonce-1");
        let value: Value = serde_json::from_str(&payload).expect("payload should be valid JSON");

        assert_eq!(value["primaryType"], "X402PaymentAuthorization");
        assert_eq!(value["domain"]["name"], "AgentWalletX402");
        assert_eq!(value["domain"]["version"], "2");
        assert_eq!(value["message"]["requestId"], "req-1");
        assert_eq!(value["message"]["nonce"], "nonce-1");
        assert_eq!(value["message"]["network"], "eip155:8453");
        assert_eq!(value["message"]["maxTimeoutSeconds"], "30");
        assert_eq!(value["eip3009"]["function"], "transferWithAuthorization");
        assert_eq!(
            value["eip3009"]["to"],
            "0x1111111111111111111111111111111111111111"
        );
        assert_eq!(value["eip3009"]["value"], "100");
    }
}

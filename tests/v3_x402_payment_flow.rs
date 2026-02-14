use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use backend::api::dto::{
    ApiResult, BuildX402PaymentHeaderInput, BuildX402PaymentHeaderResponse, GetRequestResponse,
    InitArgs, SubmitX402PaymentRequestInput, SubmitX402PaymentResultInput, X402CapabilityInput,
    X402PaymentFailureSource, X402PaymentResult,
};
use backend::domain::audit::ReasonCode;
use backend::domain::request::RequestStatus;
use candid::{decode_one, encode_one, Principal};
use pocket_ic::{PocketIc, PocketIcBuilder};

fn principal(seed: u8) -> Principal {
    Principal::self_authenticating([seed; 32])
}

fn wasm_module() -> &'static Vec<u8> {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();

    WASM.get_or_init(|| {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cargo_bin = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());

        let status = Command::new(cargo_bin)
            .current_dir(&manifest_dir)
            .args([
                "build",
                "--target",
                "wasm32-unknown-unknown",
                "--release",
                "-p",
                "backend",
            ])
            .status()
            .expect("cargo build should run for wasm module");
        assert!(
            status.success(),
            "wasm build must succeed for integration tests"
        );

        let target_dir = std::env::var("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| manifest_dir.join("target"));
        let wasm_path = target_dir.join("wasm32-unknown-unknown/release/backend.wasm");

        std::fs::read(&wasm_path)
            .unwrap_or_else(|_| panic!("failed to read wasm module at {}", wasm_path.display()))
    })
}

fn setup_canister(approvers: Vec<Principal>) -> (PocketIc, Principal) {
    let pic = PocketIcBuilder::new().with_application_subnet().build();
    let canister_id = pic.create_canister();
    pic.add_cycles(canister_id, 2_000_000_000_000);
    pic.install_canister(
        canister_id,
        wasm_module().clone(),
        encode_one(InitArgs { approvers }).expect("init args should encode"),
        None,
    );

    (pic, canister_id)
}

fn valid_payment_required(network: &str, pay_to: &str, amount: &str, scheme: &str) -> String {
    format!(
        r#"{{"x402Version":2,"accepts":[{{"scheme":"{scheme}","network":"{network}","amount":"{amount}","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"{pay_to}","maxTimeoutSeconds":30}}]}}"#
    )
}

fn submit_input(
    resource_origin: &str,
    payment_required_header: String,
    dedup_key: &str,
) -> SubmitX402PaymentRequestInput {
    SubmitX402PaymentRequestInput {
        resource_origin: resource_origin.to_string(),
        payment_required_header,
        facilitator_url: "https://facilitator.example".to_string(),
        explanation: "x402 integration request".to_string(),
        dedup_key: Some(dedup_key.to_string()),
    }
}

fn build_header_input(request_id: String, nonce: &str) -> BuildX402PaymentHeaderInput {
    BuildX402PaymentHeaderInput {
        request_id,
        facilitator_url: "https://facilitator.example".to_string(),
        supported_capabilities: vec![X402CapabilityInput {
            scheme: "exact".to_string(),
            network: "eip155:8453".to_string(),
        }],
        nonce: nonce.to_string(),
    }
}

fn update_call<T>(
    pic: &PocketIc,
    canister_id: Principal,
    caller: Principal,
    method: &str,
    arg: Vec<u8>,
) -> T
where
    T: candid::CandidType + for<'de> candid::Deserialize<'de>,
{
    let bytes = pic
        .update_call(canister_id, caller, method, arg)
        .unwrap_or_else(|err| panic!("{method} failed: {err:?}"));

    decode_one(&bytes).unwrap_or_else(|_| panic!("{method} response decode failed"))
}

fn query_call<T>(
    pic: &PocketIc,
    canister_id: Principal,
    caller: Principal,
    method: &str,
    arg: Vec<u8>,
) -> T
where
    T: candid::CandidType + for<'de> candid::Deserialize<'de>,
{
    let bytes = pic
        .query_call(canister_id, caller, method, arg)
        .unwrap_or_else(|err| panic!("{method} failed: {err:?}"));

    decode_one(&bytes).unwrap_or_else(|_| panic!("{method} response decode failed"))
}

#[test]
fn x402_happy_path_reaches_paid_and_delivered() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_request",
        encode_one(submit_input(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "x402-happy",
        ))
        .expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");
    assert_eq!(submit.status, RequestStatus::Approved);

    let header: ApiResult<BuildX402PaymentHeaderResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "build_x402_payment_header",
        encode_one(build_header_input(submit.request_id.clone(), "nonce-happy"))
            .expect("header input should encode"),
    );
    let header = header.expect("header build should succeed");
    assert_eq!(header.status, RequestStatus::SignedPaymentPayload);

    let result: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_result",
        encode_one(SubmitX402PaymentResultInput {
            request_id: submit.request_id.clone(),
            result: X402PaymentResult::PaidAndDelivered,
            payment_response: Some(r#"{"status":"ok"}"#.to_string()),
            failure_source: None,
            failure_detail: None,
            submission_id: "submission-happy".to_string(),
        })
        .expect("result input should encode"),
    );
    assert_eq!(
        result.expect("result should succeed"),
        RequestStatus::PaidAndDelivered
    );

    let request: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        agent,
        "get_request",
        encode_one(submit.request_id).expect("request id should encode"),
    );
    let request = request.expect("request should be queryable");
    assert_eq!(request.request.status, RequestStatus::PaidAndDelivered);
    assert!(request.request.spend_hold_released_at_ns.is_some());
}

#[test]
fn x402_policy_rejection_for_pay_to_mismatch() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_request",
        encode_one(submit_input(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x9999999999999999999999999999999999999999",
                "100",
                "exact",
            ),
            "x402-deny-payto",
        ))
        .expect("submit input should encode"),
    );

    let response = submit.expect("request should be recorded with deterministic rejection");
    assert_eq!(response.status, RequestStatus::Rejected);
    assert_eq!(
        response.policy_explain.reason_code,
        ReasonCode::X402_POLICY_PAY_TO_DENY
    );
}

#[test]
fn x402_unsupported_network_or_scheme_rejected() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let unsupported_network: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> =
        update_call(
            &pic,
            canister_id,
            agent,
            "submit_x402_payment_request",
            encode_one(submit_input(
                "https://api.example.com",
                valid_payment_required(
                    "eip155:1",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                    "exact",
                ),
                "x402-unsupported-network",
            ))
            .expect("submit input should encode"),
        );
    let network_err = unsupported_network.expect_err("network should fail");
    assert_eq!(
        network_err.reason_code,
        ReasonCode::X402_UNSUPPORTED_NETWORK
    );

    let unsupported_scheme: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> =
        update_call(
            &pic,
            canister_id,
            agent,
            "submit_x402_payment_request",
            encode_one(submit_input(
                "https://api.example.com",
                valid_payment_required(
                    "eip155:8453",
                    "0x1111111111111111111111111111111111111111",
                    "100",
                    "upto",
                ),
                "x402-unsupported-scheme",
            ))
            .expect("submit input should encode"),
        );
    let scheme_err = unsupported_scheme.expect_err("scheme should fail");
    assert_eq!(scheme_err.reason_code, ReasonCode::X402_UNSUPPORTED_SCHEME);
}

#[test]
fn malformed_payment_required_is_rejected() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let malformed: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_request",
        encode_one(submit_input(
            "https://api.example.com",
            r#"{"x402Version":2,"accepts":[{"scheme":"exact"}]}"#.to_string(),
            "x402-malformed",
        ))
        .expect("submit input should encode"),
    );
    let err = malformed.expect_err("malformed payload should fail");
    assert_eq!(err.reason_code, "x402_missing_required_field::network");
}

#[test]
fn replayed_payment_identity_is_rejected() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_request",
        encode_one(submit_input(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "x402-replay-id",
        ))
        .expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");

    let _: ApiResult<BuildX402PaymentHeaderResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "build_x402_payment_header",
        encode_one(build_header_input(
            submit.request_id.clone(),
            "nonce-replay",
        ))
        .expect("header input should encode"),
    );

    let first: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_result",
        encode_one(SubmitX402PaymentResultInput {
            request_id: submit.request_id.clone(),
            result: X402PaymentResult::PaymentFailed,
            payment_response: Some(r#"{"error":"transport"}"#.to_string()),
            failure_source: Some(X402PaymentFailureSource::ProtectedResource),
            failure_detail: Some("transport".to_string()),
            submission_id: "submission-replay".to_string(),
        })
        .expect("result input should encode"),
    );
    assert_eq!(
        first.expect("first result should pass"),
        RequestStatus::PaymentFailed
    );

    let replay: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_x402_payment_result",
        encode_one(SubmitX402PaymentResultInput {
            request_id: submit.request_id,
            result: X402PaymentResult::PaymentFailed,
            payment_response: Some(r#"{"error":"transport"}"#.to_string()),
            failure_source: Some(X402PaymentFailureSource::ProtectedResource),
            failure_detail: Some("transport".to_string()),
            submission_id: "submission-replay".to_string(),
        })
        .expect("result input should encode"),
    );
    let err = replay.expect_err("replay should fail");
    assert_eq!(err.reason_code, ReasonCode::X402_RESULT_REPLAY);
}

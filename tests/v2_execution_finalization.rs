use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use backend::api::dto::{
    ApiResult, GetRequestResponse, InitArgs, SubmitAgentWalletRequestInput,
    SubmitAgentWalletRequestResponse, SubmitTxFinalityCallbackInput, SubmitTxHashCallbackInput,
};
use backend::domain::audit::ReasonCode;
use backend::domain::execution::{GetSignedPayloadResponse, TxFinalityStatus};
use backend::domain::request::{RequestIntent, RequestStatus};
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

fn submit_input(amount: u128, dedup_key: &str) -> SubmitAgentWalletRequestInput {
    SubmitAgentWalletRequestInput {
        chain: "evm:8453".to_string(),
        intent: RequestIntent {
            method: "eth_sendTransaction".to_string(),
            to: "0x1111111111111111111111111111111111111111".to_string(),
            amount,
        },
        explanation: "integration test request".to_string(),
        dedup_key: Some(dedup_key.to_string()),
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
fn signed_payload_then_confirmed_finality_releases_hold() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(100, "dedup-v2-1")).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");
    assert_eq!(submit.status, RequestStatus::Approved);

    let signed: ApiResult<GetSignedPayloadResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "get_signed_payload",
        encode_one(submit.request_id.clone()).expect("request id should encode"),
    );
    let signed = signed.expect("signed payload should be available");
    assert_eq!(signed.status, RequestStatus::Processing);
    assert!(signed.signed_payload.signature_hex.starts_with("0x"));

    let tx_hash = "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let tx_hash_result: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_tx_hash_callback",
        encode_one(SubmitTxHashCallbackInput {
            request_id: submit.request_id.clone(),
            tx_hash: tx_hash.to_string(),
        })
        .expect("tx hash callback input should encode"),
    );
    assert_eq!(
        tx_hash_result.expect("tx hash should be accepted"),
        RequestStatus::Processing
    );

    let finality_result: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_tx_finality_callback",
        encode_one(SubmitTxFinalityCallbackInput {
            request_id: submit.request_id.clone(),
            status: TxFinalityStatus::Confirmed,
            block_number: Some(21928310),
            reason: None,
        })
        .expect("finality callback input should encode"),
    );
    assert_eq!(
        finality_result.expect("finality callback should succeed"),
        RequestStatus::Confirmed
    );

    let request: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        agent,
        "get_request",
        encode_one(submit.request_id).expect("request id should encode"),
    );
    let request = request.expect("request should be queryable");

    assert_eq!(request.request.status, RequestStatus::Confirmed);
    assert_eq!(request.request.tx_hash.as_deref(), Some(tx_hash));
    assert_eq!(request.request.terminal_block_number, Some(21928310));
    assert!(request.request.spend_hold_released_at_ns.is_some());
}

#[test]
fn callback_from_non_owner_is_rejected() {
    let approver = principal(9);
    let agent = principal(1);
    let attacker = principal(77);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(100, "dedup-v2-2")).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");

    let _: ApiResult<GetSignedPayloadResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "get_signed_payload",
        encode_one(submit.request_id.clone()).expect("request id should encode"),
    );

    let callback: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        attacker,
        "submit_tx_hash_callback",
        encode_one(SubmitTxHashCallbackInput {
            request_id: submit.request_id,
            tx_hash: "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                .to_string(),
        })
        .expect("tx hash callback input should encode"),
    );

    let err = callback.expect_err("non-owner callback must fail");
    assert_eq!(err.reason_code, ReasonCode::UNAUTHORIZED_CALLBACK_CALLER);
}

#[test]
fn dedup_and_tx_hash_replay_are_rejected() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let first: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(100, "dedup-replay")).expect("submit input should encode"),
    );
    let first = first.expect("first submit should succeed");

    let second: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(100, "dedup-replay")).expect("submit input should encode"),
    );
    let err = second.expect_err("duplicate dedup key must fail");
    assert_eq!(err.reason_code, ReasonCode::DUPLICATE_DEDUP_KEY);

    let second_request: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(101, "dedup-replay-2")).expect("submit input should encode"),
    );
    let second_request = second_request.expect("second unique request should succeed");

    let _: ApiResult<GetSignedPayloadResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "get_signed_payload",
        encode_one(first.request_id.clone()).expect("request id should encode"),
    );
    let _: ApiResult<GetSignedPayloadResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "get_signed_payload",
        encode_one(second_request.request_id.clone()).expect("request id should encode"),
    );

    let shared_hash = "0xcccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    let first_hash: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_tx_hash_callback",
        encode_one(SubmitTxHashCallbackInput {
            request_id: first.request_id,
            tx_hash: shared_hash.to_string(),
        })
        .expect("tx hash callback input should encode"),
    );
    assert_eq!(
        first_hash.expect("first hash should succeed"),
        RequestStatus::Processing
    );

    let second_hash: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_tx_hash_callback",
        encode_one(SubmitTxHashCallbackInput {
            request_id: second_request.request_id,
            tx_hash: shared_hash.to_string(),
        })
        .expect("tx hash callback input should encode"),
    );
    let replay_err = second_hash.expect_err("replayed tx hash must fail");
    assert_eq!(replay_err.reason_code, ReasonCode::REPLAY_TX_HASH);
}

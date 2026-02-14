use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use backend::api::dto::{
    ApiResult, GetRequestResponse, InitArgs, ListPendingApprovalsResponse, PaginationInput,
    SubmitAgentWalletRequestInput, SubmitAgentWalletRequestResponse,
};
use backend::domain::approval::ApprovalDecision;
use backend::domain::audit::{AuditEventType, ReasonCode};
use backend::domain::policy::PolicyDecision;
use backend::domain::request::{RequestIntent, RequestStatus};
use candid::{decode_one, encode_args, encode_one, Principal};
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

fn submit_input(amount: u128) -> SubmitAgentWalletRequestInput {
    SubmitAgentWalletRequestInput {
        chain: "evm:8453".to_string(),
        intent: RequestIntent {
            method: "eth_sendTransaction".to_string(),
            to: "0x1111111111111111111111111111111111111111".to_string(),
            amount,
        },
        explanation: "integration test request".to_string(),
        dedup_key: Some(format!("dedup-{amount}")),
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
fn auto_approve_request_path() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(100)).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");

    assert_eq!(submit.status, RequestStatus::Approved);
    assert_eq!(submit.policy_decision, PolicyDecision::AutoApprove);

    let request: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        agent,
        "get_request",
        encode_one(submit.request_id).expect("request id should encode"),
    );
    let request = request.expect("request should be queryable");
    assert_eq!(request.request.status, RequestStatus::Approved);
}

#[test]
fn escalate_then_approve_path() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(5_000)).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");
    assert_eq!(submit.status, RequestStatus::PendingApproval);

    let approve: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        approver,
        "submit_request_approval",
        encode_args((submit.request_id.clone(), ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        approve.expect("approval should succeed"),
        RequestStatus::Approved
    );

    let pending: ListPendingApprovalsResponse = query_call(
        &pic,
        canister_id,
        approver,
        "list_pending_approvals",
        encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
    );

    assert!(pending
        .items
        .iter()
        .all(|item| item.request_id != submit.request_id));
}

#[test]
fn escalate_then_reject_path() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(5_000)).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");

    let reject: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        approver,
        "submit_request_approval",
        encode_args((submit.request_id, ApprovalDecision::Reject))
            .expect("approval args should encode"),
    );
    assert_eq!(
        reject.expect("rejection should succeed"),
        RequestStatus::Rejected
    );
}

#[test]
fn unauthorized_approval_caller_is_rejected() {
    let approver = principal(9);
    let unauthorized = principal(99);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(5_000)).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");

    let approval: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        unauthorized,
        "submit_request_approval",
        encode_args((submit.request_id.clone(), ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    let err = approval.expect_err("unauthorized caller must fail");
    assert_eq!(err.reason_code, ReasonCode::UNAUTHORIZED_APPROVER);

    let request: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        agent,
        "get_request",
        encode_one(submit.request_id).expect("request id should encode"),
    );
    let request = request.expect("request should be queryable");
    assert!(request
        .audit_events
        .iter()
        .any(|event| event.event_type == AuditEventType::AuthorizationRejected));
}

#[test]
fn invalid_approval_transition_rejection() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(5_000)).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");

    let approve_once: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        approver,
        "submit_request_approval",
        encode_args((submit.request_id.clone(), ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        approve_once.expect("first approval should succeed"),
        RequestStatus::Approved
    );

    let approve_twice: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        approver,
        "submit_request_approval",
        encode_args((submit.request_id, ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    let err = approve_twice.expect_err("second approval should fail");
    assert_eq!(err.reason_code, "invalid_transition::approved_approved");
}

#[test]
fn state_persists_across_canister_upgrade() {
    let approver = principal(9);
    let agent = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver]);

    let submit: ApiResult<SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent,
        "submit_agent_wallet_request",
        encode_one(submit_input(5_000)).expect("submit input should encode"),
    );
    let submit = submit.expect("submit should succeed");
    assert_eq!(submit.status, RequestStatus::PendingApproval);

    pic.upgrade_canister(canister_id, wasm_module().clone(), vec![], None)
        .expect("upgrade should succeed");

    let request_after_upgrade: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        agent,
        "get_request",
        encode_one(submit.request_id.clone()).expect("request id should encode"),
    );
    let request_after_upgrade =
        request_after_upgrade.expect("request should survive canister upgrade");
    assert_eq!(
        request_after_upgrade.request.status,
        RequestStatus::PendingApproval
    );

    let pending_after_upgrade: ListPendingApprovalsResponse = query_call(
        &pic,
        canister_id,
        approver,
        "list_pending_approvals",
        encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
    );
    assert_eq!(pending_after_upgrade.items.len(), 1);
    assert_eq!(pending_after_upgrade.items[0].request_id, submit.request_id);

    let approve_after_upgrade: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        approver,
        "submit_request_approval",
        encode_args((submit.request_id.clone(), ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        approve_after_upgrade.expect("approval should work after upgrade"),
        RequestStatus::Approved
    );
}

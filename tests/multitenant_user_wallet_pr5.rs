mod support;

use backend::api::dto::{ApiResult, SubmitAgentWalletRequestInput};
use backend::config::RuntimeConfigInput;
use backend::domain::request::RequestStatus;
use candid::encode_one;
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, create_wallet, principal,
    register_agent, register_user, setup_canister_with_config, transfer_intent, update_call,
};

#[test]
fn wallet_scoped_dedup_and_rate_limit_isolation() {
    let controller = principal(42);
    let owner = principal(10);
    let wallet_a_agent = principal(20);
    let wallet_b_agent = principal(21);

    let (pic, canister_id) = setup_canister_with_config(
        vec![],
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
            max_requests_per_minute_per_agent: Some(1),
            max_active_requests_per_agent: Some(100),
            ..RuntimeConfigInput::default()
        }),
    );

    let _ = register_user(&pic, canister_id, owner);
    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(1_000, false),
    );

    let agent_a = register_agent(&pic, canister_id, controller, wallet_a_agent);
    let agent_b = register_agent(&pic, canister_id, controller, wallet_b_agent);
    let _binding_a = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &agent_a.agent_id,
        vec![policy_id.clone()],
    );
    let _binding_b = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &agent_b.agent_id,
        vec![policy_id],
    );

    let wallet_a = create_wallet(&pic, canister_id, owner, wallet_a_agent, "wallet-a");
    let wallet_b = create_wallet(&pic, canister_id, owner, wallet_b_agent, "wallet-b");

    let wallet_a_first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> =
        update_call(
            &pic,
            canister_id,
            owner,
            "submit_agent_wallet_request",
            encode_one(SubmitAgentWalletRequestInput {
                wallet_id: wallet_a.wallet_id.clone(),
                intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
                explanation: "wallet-a first".to_string(),
                dedup_key: Some("shared-dedup".to_string()),
            })
            .expect("submit input should encode"),
        );
    assert_eq!(
        wallet_a_first
            .expect("wallet-a first request should pass")
            .status,
        RequestStatus::Approved
    );

    let wallet_a_duplicate: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> =
        update_call(
            &pic,
            canister_id,
            owner,
            "submit_agent_wallet_request",
            encode_one(SubmitAgentWalletRequestInput {
                wallet_id: wallet_a.wallet_id.clone(),
                intent: transfer_intent(11, "0x1111111111111111111111111111111111111111"),
                explanation: "wallet-a duplicate dedup".to_string(),
                dedup_key: Some("shared-dedup".to_string()),
            })
            .expect("submit input should encode"),
        );
    assert_eq!(
        wallet_a_duplicate
            .expect_err("duplicate dedup key in same wallet should fail")
            .reason_code,
        "duplicate_dedup_key"
    );

    let wallet_a_rate_limited: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> =
        update_call(
            &pic,
            canister_id,
            owner,
            "submit_agent_wallet_request",
            encode_one(SubmitAgentWalletRequestInput {
                wallet_id: wallet_a.wallet_id.clone(),
                intent: transfer_intent(12, "0x1111111111111111111111111111111111111111"),
                explanation: "wallet-a second unique request".to_string(),
                dedup_key: Some("wallet-a-rate-limit".to_string()),
            })
            .expect("submit input should encode"),
        );
    assert_eq!(
        wallet_a_rate_limited
            .expect_err("wallet-a should hit minute rate limit")
            .reason_code,
        "agent_usage_limit_exceeded::rate_per_minute"
    );

    let wallet_b_first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> =
        update_call(
            &pic,
            canister_id,
            owner,
            "submit_agent_wallet_request",
            encode_one(SubmitAgentWalletRequestInput {
                wallet_id: wallet_b.wallet_id.clone(),
                intent: transfer_intent(13, "0x1111111111111111111111111111111111111111"),
                explanation: "wallet-b first".to_string(),
                dedup_key: Some("shared-dedup".to_string()),
            })
            .expect("submit input should encode"),
        );
    assert_eq!(
        wallet_b_first
            .expect("wallet-b should not be throttled by wallet-a usage")
            .status,
        RequestStatus::Approved
    );
}

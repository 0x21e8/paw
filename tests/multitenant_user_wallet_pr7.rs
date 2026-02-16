mod support;

use backend::api::dto::{
    ApiResult, CreateWalletInput, CreateWalletResponse, ListWalletRequestsResponse,
    RegisterUserInput, RegisterUserResponse, SubmitAgentWalletRequestInput,
};
use backend::config::RuntimeConfigInput;
use candid::encode_one;
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, link_wallet_agent_via_invite, principal,
    query_call, setup_canister_with_config, transfer_intent, update_call,
};

#[test]
fn list_wallet_requests_is_wallet_scoped_and_owner_enforced() {
    let controller = principal(42);
    let owner = principal(10);
    let attacker = principal(11);
    let agent_a = principal(20);
    let agent_b = principal(21);

    let (pic, canister_id) = setup_canister_with_config(
        vec![],
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
            ..RuntimeConfigInput::default()
        }),
    );

    let owner_registered: ApiResult<RegisterUserResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some("owner".to_string()),
            invite_code: None,
        })
        .expect("register input should encode"),
    );
    assert!(
        owner_registered.is_ok(),
        "owner registration should succeed"
    );

    let attacker_registered: ApiResult<RegisterUserResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some("attacker".to_string()),
            invite_code: None,
        })
        .expect("register input should encode"),
    );
    assert!(
        attacker_registered.is_ok(),
        "attacker registration should succeed"
    );

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(1_000, false),
    );

    let wallet_a: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "create_wallet",
        encode_one(CreateWalletInput {
            label: "wallet-a".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_a = wallet_a.expect("wallet-a should be created").wallet;

    let wallet_b: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "create_wallet",
        encode_one(CreateWalletInput {
            label: "wallet-b".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_b = wallet_b.expect("wallet-b should be created").wallet;
    let claimed_a = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        agent_a,
        &wallet_a.wallet_id,
        1_000_000,
    );
    let claimed_b = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        agent_b,
        &wallet_b.wallet_id,
        1_000_000,
    );
    let _binding_a = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &claimed_a.agent.agent_id,
        vec![policy_id.clone()],
    );
    let _binding_b = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &claimed_b.agent.agent_id,
        vec![policy_id],
    );

    let submitted_a: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet_a.wallet_id.clone(),
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "wallet-a request".to_string(),
            dedup_key: Some("pr7-wallet-a".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submitted_a = submitted_a.expect("wallet-a request should succeed");

    let submitted_b: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet_b.wallet_id.clone(),
            intent: transfer_intent(11, "0x1111111111111111111111111111111111111111"),
            explanation: "wallet-b request".to_string(),
            dedup_key: Some("pr7-wallet-b".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submitted_b = submitted_b.expect("wallet-b request should succeed");

    let listed_a: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        owner,
        "list_wallet_requests",
        candid::encode_args((
            wallet_a.wallet_id.clone(),
            Option::<backend::api::dto::PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    let listed_a = listed_a.expect("wallet-a list should succeed");
    assert_eq!(listed_a.total, 1);
    assert_eq!(listed_a.items[0].id, submitted_a.request_id);
    assert_eq!(listed_a.items[0].wallet_id, wallet_a.wallet_id);

    let listed_b: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        owner,
        "list_wallet_requests",
        candid::encode_args((
            wallet_b.wallet_id.clone(),
            Option::<backend::api::dto::PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    let listed_b = listed_b.expect("wallet-b list should succeed");
    assert_eq!(listed_b.total, 1);
    assert_eq!(listed_b.items[0].id, submitted_b.request_id);
    assert_eq!(listed_b.items[0].wallet_id, wallet_b.wallet_id);

    let unauthorized: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        attacker,
        "list_wallet_requests",
        candid::encode_args((
            wallet_a.wallet_id,
            Option::<backend::api::dto::PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    let unauthorized = unauthorized.expect_err("non-owner should be rejected");
    assert_eq!(unauthorized.reason_code, "unauthorized_wallet_owner");
}

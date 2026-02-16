mod support;

use backend::api::dto::{
    ApiResult, CreateWalletInput, CreateWalletResponse, GetRequestResponse, PaginationInput,
    RegisterUserInput, RegisterUserResponse, SubmitAgentWalletRequestInput,
};
use backend::config::RuntimeConfigInput;
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one};
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, link_wallet_agent_via_invite, principal,
    query_call, setup_canister_with_config, transfer_intent, update_call,
};

#[test]
fn same_user_can_submit_requests_from_two_wallets_distinctly() {
    let controller = principal(42);
    let owner = principal(10);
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

    let registration: ApiResult<RegisterUserResponse> = update_call(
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
    assert!(registration.is_ok(), "owner registration should succeed");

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
    let wallet_a = wallet_a.expect("wallet-a creation should succeed").wallet;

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
    let wallet_b = wallet_b.expect("wallet-b creation should succeed").wallet;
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
            dedup_key: Some("slice3-wallet-a".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submitted_a = submitted_a.expect("wallet-a request should submit");
    assert_eq!(submitted_a.status, RequestStatus::Approved);

    let submitted_b: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet_b.wallet_id.clone(),
            intent: transfer_intent(12, "0x1111111111111111111111111111111111111111"),
            explanation: "wallet-b request".to_string(),
            dedup_key: Some("slice3-wallet-b".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submitted_b = submitted_b.expect("wallet-b request should submit");
    assert_eq!(submitted_b.status, RequestStatus::Approved);
    assert_ne!(submitted_a.request_id, submitted_b.request_id);

    let request_a: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        controller,
        "get_request",
        encode_args((
            submitted_a.request_id,
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(10),
            }),
        ))
        .expect("get_request args should encode"),
    );
    let request_a = request_a.expect("request-a should load");
    assert_eq!(request_a.request.wallet_id, wallet_a.wallet_id);
    assert_eq!(request_a.request.submitted_by, owner);

    let request_b: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        controller,
        "get_request",
        encode_args((
            submitted_b.request_id,
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(10),
            }),
        ))
        .expect("get_request args should encode"),
    );
    let request_b = request_b.expect("request-b should load");
    assert_eq!(request_b.request.wallet_id, wallet_b.wallet_id);
    assert_eq!(request_b.request.submitted_by, owner);
}

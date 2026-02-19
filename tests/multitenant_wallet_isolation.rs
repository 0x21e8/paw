mod support;

use backend::api::dto::{
    ApiResult, BuildSignedEvmTransactionInput, CreateWalletInput, CreateWalletResponse,
    GetRequestResponse, ListWalletRequestsResponse, PaginationInput, RegisterUserInput,
    RegisterUserResponse, SubmitAgentWalletRequestInput, SubmitTxHashCallbackInput,
};
use backend::config::RuntimeConfigInput;
use backend::domain::execution::BuildSignedEvmTransactionResponse;
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one};
use support::{
    allow_transfer_spec, bind_wallet_policy, create_policy, create_wallet,
    link_wallet_agent_via_invite, principal, query_call, register_agent, register_user,
    setup_canister_with_config, transfer_intent, update_call,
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
    let _claimed_a = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        agent_a,
        &wallet_a.wallet_id,
        1_000_000,
    );
    let _claimed_b = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        agent_b,
        &wallet_b.wallet_id,
        1_000_000,
    );
    let _binding_a = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &wallet_a.wallet_id,
        vec![policy_id.clone()],
    );
    let _binding_b = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &wallet_b.wallet_id,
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

#[test]
fn cross_tenant_request_actions_are_rejected_for_non_owner_even_if_they_own_another_wallet() {
    let controller = principal(42);
    let owner = principal(10);
    let attacker = principal(11);
    let delegated_agent = principal(12);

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

    let owner_policy = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(1_000, false),
    );
    let owner_wallet: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "create_wallet",
        encode_one(CreateWalletInput {
            label: "owner-wallet".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let owner_wallet = owner_wallet
        .expect("owner wallet creation should succeed")
        .wallet;
    let _claimed_owner_wallet = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        delegated_agent,
        &owner_wallet.wallet_id,
        1_000_000,
    );
    let _owner_binding = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &owner_wallet.wallet_id,
        vec![owner_policy],
    );

    let attacker_wallet: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "create_wallet",
        encode_one(CreateWalletInput {
            label: "attacker-wallet".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    assert!(
        attacker_wallet.is_ok(),
        "attacker should still own a distinct wallet"
    );

    let submitted: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: owner_wallet.wallet_id.clone(),
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "owner request".to_string(),
            dedup_key: Some("pr4-owner-request".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submitted = submitted.expect("owner request submission should succeed");
    assert_eq!(submitted.status, RequestStatus::Approved);

    let owner_signed: ApiResult<BuildSignedEvmTransactionResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "build_signed_evm_transaction",
        encode_one(BuildSignedEvmTransactionInput {
            request_id: submitted.request_id.clone(),
            nonce: "1".to_string(),
            gas_limit: "21000".to_string(),
            max_fee_per_gas: "1000000000".to_string(),
            max_priority_fee_per_gas: "100000000".to_string(),
        })
        .expect("request id should encode"),
    );
    assert_eq!(
        owner_signed
            .expect("owner should be authorized to sign their own wallet request")
            .status,
        RequestStatus::Processing
    );

    let attacker_signed: ApiResult<BuildSignedEvmTransactionResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "build_signed_evm_transaction",
        encode_one(BuildSignedEvmTransactionInput {
            request_id: submitted.request_id.clone(),
            nonce: "1".to_string(),
            gas_limit: "21000".to_string(),
            max_fee_per_gas: "1000000000".to_string(),
            max_priority_fee_per_gas: "100000000".to_string(),
        })
        .expect("request id should encode"),
    );
    let sign_err = attacker_signed.expect_err("non-owner signer should be rejected");
    assert_eq!(sign_err.reason_code, "unauthorized_signer");

    let attacker_hash: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        attacker,
        "submit_tx_hash_callback",
        encode_one(SubmitTxHashCallbackInput {
            request_id: submitted.request_id.clone(),
            tx_hash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_string(),
        })
        .expect("tx hash input should encode"),
    );
    let callback_err = attacker_hash.expect_err("non-owner callback should be rejected");
    assert_eq!(callback_err.reason_code, "unauthorized_callback_caller");

    let delegated_view: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        delegated_agent,
        "get_request",
        encode_args((
            submitted.request_id.clone(),
            Option::<PaginationInput>::None,
        ))
        .expect("get request args should encode"),
    );
    let delegated_view = delegated_view
        .expect("wallet-bound delegated agent should be able to read request details");
    assert_eq!(delegated_view.request.wallet_id, owner_wallet.wallet_id);
    assert_eq!(delegated_view.request.agent_principal, delegated_agent);

    let cross_tenant_view: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        attacker,
        "get_request",
        encode_args((submitted.request_id, Option::<PaginationInput>::None))
            .expect("get request args should encode"),
    );
    let view_err = cross_tenant_view.expect_err("non-owner request read should fail");
    assert_eq!(view_err.reason_code, "unauthorized_wallet_owner");
}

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

    let _agent_a = register_agent(&pic, canister_id, controller, wallet_a_agent);
    let _agent_b = register_agent(&pic, canister_id, controller, wallet_b_agent);

    let wallet_a = create_wallet(&pic, canister_id, owner, wallet_a_agent, "wallet-a");
    let wallet_b = create_wallet(&pic, canister_id, owner, wallet_b_agent, "wallet-b");
    let _binding_a = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &wallet_a.wallet_id,
        vec![policy_id.clone()],
    );
    let _binding_b = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &wallet_b.wallet_id,
        vec![policy_id],
    );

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

#[test]
fn list_wallet_requests_is_wallet_scoped_and_owner_or_bound_agent_enforced() {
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
    let _claimed_a = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        agent_a,
        &wallet_a.wallet_id,
        1_000_000,
    );
    let _claimed_b = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        owner,
        agent_b,
        &wallet_b.wallet_id,
        1_000_000,
    );
    let _binding_a = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &wallet_a.wallet_id,
        vec![policy_id.clone()],
    );
    let _binding_b = bind_wallet_policy(
        &pic,
        canister_id,
        owner,
        &wallet_b.wallet_id,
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
        candid::encode_args((wallet_a.wallet_id.clone(), Option::<PaginationInput>::None))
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
        candid::encode_args((wallet_b.wallet_id.clone(), Option::<PaginationInput>::None))
            .expect("list args should encode"),
    );
    let listed_b = listed_b.expect("wallet-b list should succeed");
    assert_eq!(listed_b.total, 1);
    assert_eq!(listed_b.items[0].id, submitted_b.request_id);
    assert_eq!(listed_b.items[0].wallet_id, wallet_b.wallet_id);

    let listed_a_by_bound_agent: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        agent_a,
        "list_wallet_requests",
        candid::encode_args((wallet_a.wallet_id.clone(), Option::<PaginationInput>::None))
            .expect("list args should encode"),
    );
    let listed_a_by_bound_agent =
        listed_a_by_bound_agent.expect("bound wallet agent should list wallet requests");
    assert_eq!(listed_a_by_bound_agent.total, 1);
    assert_eq!(listed_a_by_bound_agent.items[0].id, submitted_a.request_id);

    let wrong_bound_agent: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        agent_b,
        "list_wallet_requests",
        candid::encode_args((wallet_a.wallet_id.clone(), Option::<PaginationInput>::None))
            .expect("list args should encode"),
    );
    let wrong_bound_agent = wrong_bound_agent.expect_err("unbound agent should be rejected");
    assert_eq!(wrong_bound_agent.reason_code, "unauthorized_wallet_owner");

    let unauthorized: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        attacker,
        "list_wallet_requests",
        candid::encode_args((wallet_a.wallet_id.clone(), Option::<PaginationInput>::None))
            .expect("list args should encode"),
    );
    let unauthorized = unauthorized.expect_err("non-owner should be rejected");
    assert_eq!(unauthorized.reason_code, "unauthorized_wallet_owner");

    let controller_view: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        controller,
        "list_wallet_requests",
        candid::encode_args((wallet_a.wallet_id, Option::<PaginationInput>::None))
            .expect("list args should encode"),
    );
    let controller_view = controller_view.expect_err("controller should not bypass wallet scoping");
    assert_eq!(controller_view.reason_code, "unauthorized_wallet_owner");
}

#[test]
fn list_wallet_requests_supports_pagination_for_recovery_resume() {
    let controller = principal(42);
    let owner = principal(10);
    let wallet_agent = principal(20);

    let (pic, canister_id) = setup_canister_with_config(
        vec![],
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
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

    let _agent = register_agent(&pic, canister_id, controller, wallet_agent);
    let wallet = create_wallet(&pic, canister_id, owner, wallet_agent, "wallet-list");
    let _binding = bind_wallet_policy(&pic, canister_id, owner, &wallet.wallet_id, vec![policy_id]);

    let first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(12, "0x1111111111111111111111111111111111111111"),
            explanation: "wallet list recovery one".to_string(),
            dedup_key: Some("list-recovery-one".to_string()),
        })
        .expect("submit input should encode"),
    );
    let first = first.expect("first recovery request should pass");

    let second: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(13, "0x1111111111111111111111111111111111111111"),
            explanation: "wallet list recovery two".to_string(),
            dedup_key: Some("list-recovery-two".to_string()),
        })
        .expect("submit input should encode"),
    );
    let second = second.expect("second recovery request should pass");

    let listed_all: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        wallet_agent,
        "list_wallet_requests",
        candid::encode_args((
            wallet.wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(10),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_all = listed_all.expect("wallet list should succeed for bound agent");
    assert_eq!(listed_all.total, 2);
    assert_eq!(listed_all.items.len(), 2);
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.id == first.request_id));
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.id == second.request_id));
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.dedup_key.as_deref() == Some("list-recovery-one")));
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.dedup_key.as_deref() == Some("list-recovery-two")));

    let listed_first: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        wallet_agent,
        "list_wallet_requests",
        candid::encode_args((
            wallet.wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_first = listed_first.expect("wallet list page one should succeed");
    let listed_second: ApiResult<ListWalletRequestsResponse> = query_call(
        &pic,
        canister_id,
        wallet_agent,
        "list_wallet_requests",
        candid::encode_args((
            wallet.wallet_id,
            Some(PaginationInput {
                offset: Some(1),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_second = listed_second.expect("wallet list page two should succeed");

    assert_eq!(listed_first.total, 2);
    assert_eq!(listed_second.total, 2);
    assert_eq!(listed_first.items.len(), 1);
    assert_eq!(listed_second.items.len(), 1);
    assert_ne!(
        listed_first.items[0].id, listed_second.items[0].id,
        "pagination must preserve distinct recovery requests"
    );
}

#[test]
fn get_request_returns_paginated_audit_events_for_recovery_resume() {
    let controller = principal(42);
    let owner = principal(10);
    let wallet_agent = principal(20);
    let attacker = principal(11);

    let (pic, canister_id) = setup_canister_with_config(
        vec![],
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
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

    let _agent = register_agent(&pic, canister_id, controller, wallet_agent);
    let wallet = create_wallet(&pic, canister_id, owner, wallet_agent, "wallet-request-get");
    let _binding = bind_wallet_policy(&pic, canister_id, owner, &wallet.wallet_id, vec![policy_id]);

    let submitted: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(12, "0x1111111111111111111111111111111111111111"),
            explanation: "wallet request get page".to_string(),
            dedup_key: Some("request-get-page".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submitted = submitted.expect("request should be submitted");

    let request_page: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        wallet_agent,
        "get_request",
        encode_args((
            submitted.request_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(1),
            }),
        ))
        .expect("get request args should encode"),
    );
    let request_page = request_page.expect("wallet-bound agent should read request");
    assert_eq!(request_page.request.id, submitted.request_id);
    assert_eq!(request_page.request.wallet_id, wallet.wallet_id);
    assert!(request_page.audit_events_total >= 1);
    assert!(request_page.audit_events.len() <= request_page.audit_events_total as usize);

    let unauthorized: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        attacker,
        "get_request",
        encode_args((submitted.request_id, Option::<PaginationInput>::None))
            .expect("get request args should encode"),
    );
    let unauthorized = unauthorized.expect_err("attacker should not read another wallet's request");
    assert_eq!(unauthorized.reason_code, "unauthorized_wallet_owner");
}

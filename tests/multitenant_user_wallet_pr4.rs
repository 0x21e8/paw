mod support;

use backend::api::dto::{
    ApiResult, CreateWalletInput, CreateWalletResponse, GetRequestResponse, RegisterUserInput,
    RegisterUserResponse, SubmitAgentWalletRequestInput, SubmitTxHashCallbackInput,
};
use backend::config::RuntimeConfigInput;
use backend::domain::execution::GetSignedPayloadResponse;
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one};
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, principal, query_call, register_agent,
    setup_canister_with_config, transfer_intent, update_call,
};

#[test]
fn cross_tenant_request_actions_are_rejected_for_non_owner_even_if_they_own_another_wallet() {
    let controller = principal(42);
    let owner = principal(10);
    let attacker = principal(11);
    let attacker_wallet_agent = principal(12);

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

    // Intentionally bind the owner's wallet to attacker principal as the wallet's agent identity.
    let owner_policy = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(1_000, false),
    );
    let owner_wallet_agent = register_agent(&pic, canister_id, controller, attacker);
    let _owner_binding = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &owner_wallet_agent.agent_id,
        vec![owner_policy],
    );

    let owner_wallet: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: attacker,
            label: "owner-wallet".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let owner_wallet = owner_wallet
        .expect("owner wallet creation should succeed")
        .wallet;

    let attacker_wallet: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: attacker_wallet_agent,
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

    // The owner must be able to retrieve signed payload for their own wallet request.
    let owner_signed: ApiResult<GetSignedPayloadResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "get_signed_payload",
        encode_one(submitted.request_id.clone()).expect("request id should encode"),
    );
    assert_eq!(
        owner_signed
            .expect("owner should be authorized to sign their own wallet request")
            .status,
        RequestStatus::Processing
    );

    let attacker_signed: ApiResult<GetSignedPayloadResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "get_signed_payload",
        encode_one(submitted.request_id.clone()).expect("request id should encode"),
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

    let cross_tenant_view: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        attacker,
        "get_request",
        encode_args((
            submitted.request_id,
            Option::<backend::api::dto::PaginationInput>::None,
        ))
        .expect("get request args should encode"),
    );
    let view_err = cross_tenant_view.expect_err("non-owner request read should fail");
    assert_eq!(view_err.reason_code, "unauthorized_wallet_owner");
}

mod support;

use backend::api::dto::{
    ApiResult, CreateWalletInput, CreateWalletResponse, GetWalletResponse, ListWalletsResponse,
    PaginationInput, RegisterUserInput, RegisterUserResponse,
};
use backend::config::RuntimeConfigInput;
use candid::encode_one;
use support::{principal, query_call, setup_canister_with_config, update_call};

#[test]
fn two_users_can_register_and_list_only_their_own_wallets() {
    let controller = principal(42);
    let (pic, canister_id) = setup_canister_with_config(
        vec![],
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
            ..RuntimeConfigInput::default()
        }),
    );

    let user_a = principal(10);
    let user_b = principal(11);

    let registered_a: ApiResult<RegisterUserResponse> = update_call(
        &pic,
        canister_id,
        user_a,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some("user-a".to_string()),
            invite_code: None,
        })
        .expect("register input should encode"),
    );
    assert_eq!(
        registered_a
            .expect("registration should succeed")
            .user
            .principal,
        user_a
    );

    let registered_b: ApiResult<RegisterUserResponse> = update_call(
        &pic,
        canister_id,
        user_b,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some("user-b".to_string()),
            invite_code: None,
        })
        .expect("register input should encode"),
    );
    assert_eq!(
        registered_b
            .expect("registration should succeed")
            .user
            .principal,
        user_b
    );

    let wallet_a1: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        user_a,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: principal(20),
            label: "a-1".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_a1 = wallet_a1.expect("wallet creation should succeed").wallet;

    let wallet_a2: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        user_a,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: principal(21),
            label: "a-2".to_string(),
            metadata: Some("ops".to_string()),
        })
        .expect("create wallet input should encode"),
    );
    let wallet_a2 = wallet_a2.expect("wallet creation should succeed").wallet;

    let wallet_b: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        user_b,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: principal(22),
            label: "b-1".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_b = wallet_b.expect("wallet creation should succeed").wallet;

    let listed_a: ListWalletsResponse = query_call(
        &pic,
        canister_id,
        user_a,
        "list_my_wallets",
        encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
    );
    assert_eq!(listed_a.total, 2);
    assert_eq!(listed_a.items.len(), 2);
    assert!(listed_a
        .items
        .iter()
        .all(|wallet| wallet.owner_principal == user_a));
    assert!(listed_a
        .items
        .iter()
        .any(|wallet| wallet.wallet_id == wallet_a1.wallet_id));
    assert!(listed_a
        .items
        .iter()
        .any(|wallet| wallet.wallet_id == wallet_a2.wallet_id));

    let listed_b: ListWalletsResponse = query_call(
        &pic,
        canister_id,
        user_b,
        "list_my_wallets",
        encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
    );
    assert_eq!(listed_b.total, 1);
    assert_eq!(listed_b.items.len(), 1);
    assert_eq!(listed_b.items[0].owner_principal, user_b);
    assert_eq!(listed_b.items[0].wallet_id, wallet_b.wallet_id);

    let cross_tenant_lookup: ApiResult<GetWalletResponse> = query_call(
        &pic,
        canister_id,
        user_a,
        "get_wallet",
        encode_one(wallet_b.wallet_id.clone()).expect("wallet id should encode"),
    );
    let err = cross_tenant_lookup.expect_err("cross-tenant wallet read should fail");
    assert_eq!(err.reason_code, "unauthorized_wallet_owner");
}

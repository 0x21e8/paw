mod support;

use backend::api::dto::{ApiResult, CreateWalletInput, CreateWalletResponse, RegisterUserInput};
use backend::config::RuntimeConfigInput;
use candid::encode_one;
use support::{principal, setup_canister_with_config, update_call};

#[test]
fn same_user_wallets_get_distinct_evm_addresses() {
    let controller = principal(42);
    let (pic, canister_id) = setup_canister_with_config(
        vec![],
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
            ..RuntimeConfigInput::default()
        }),
    );

    let user = principal(10);
    let registered: ApiResult<backend::api::dto::RegisterUserResponse> = update_call(
        &pic,
        canister_id,
        user,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some("user".to_string()),
            invite_code: None,
        })
        .expect("register input should encode"),
    );
    assert!(registered.is_ok(), "registration should succeed");

    let wallet_a: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        user,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: principal(20),
            label: "wallet-a".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_a = wallet_a
        .expect("first wallet creation should succeed")
        .wallet;

    let wallet_b: ApiResult<CreateWalletResponse> = update_call(
        &pic,
        canister_id,
        user,
        "create_wallet",
        encode_one(CreateWalletInput {
            agent_principal: principal(21),
            label: "wallet-b".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_b = wallet_b
        .expect("second wallet creation should succeed")
        .wallet;

    assert_eq!(wallet_a.evm_address.len(), 42);
    assert_eq!(wallet_b.evm_address.len(), 42);
    assert!(wallet_a.evm_address.starts_with("0x"));
    assert!(wallet_b.evm_address.starts_with("0x"));
    assert_ne!(wallet_a.evm_address, wallet_b.evm_address);
}

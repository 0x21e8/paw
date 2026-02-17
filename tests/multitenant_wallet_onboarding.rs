mod support;

use backend::api::dto::{
    ApiResult, CreateAgentInviteInput, CreateWalletInput, CreateWalletResponse, GetWalletResponse,
    ListInvitesResponse, ListWalletsResponse, PaginationInput, RegisterUserInput,
    RegisterUserResponse,
};
use backend::config::RuntimeConfigInput;
use candid::encode_one;
use support::{
    link_wallet_agent_via_invite, principal, query_call, setup_canister_with_config, update_call,
};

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
    let wallet_b_agent = principal(12);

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
            label: "b-1".to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );
    let wallet_b = wallet_b.expect("wallet creation should succeed").wallet;
    let _claimed_wallet_b_agent = link_wallet_agent_via_invite(
        &pic,
        canister_id,
        user_b,
        wallet_b_agent,
        &wallet_b.wallet_id,
        1_000_000,
    );

    let listed_a: ListWalletsResponse = query_call(
        &pic,
        canister_id,
        user_a,
        "list_my_wallets",
        encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
    );
    assert_eq!(listed_a.total, 3);
    assert_eq!(listed_a.items.len(), 3);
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
    assert_eq!(listed_b.total, 2);
    assert_eq!(listed_b.items.len(), 2);
    assert!(listed_b
        .items
        .iter()
        .all(|wallet| wallet.owner_principal == user_b));
    assert!(listed_b
        .items
        .iter()
        .any(|wallet| wallet.wallet_id == wallet_b.wallet_id));

    let cross_tenant_lookup: ApiResult<GetWalletResponse> = query_call(
        &pic,
        canister_id,
        user_a,
        "get_wallet",
        encode_one(wallet_b.wallet_id.clone()).expect("wallet id should encode"),
    );
    let err = cross_tenant_lookup.expect_err("cross-tenant wallet read should fail");
    assert_eq!(err.reason_code, "unauthorized_wallet_owner");

    let bound_agent_lookup: ApiResult<GetWalletResponse> = query_call(
        &pic,
        canister_id,
        wallet_b_agent,
        "get_wallet",
        encode_one(wallet_b.wallet_id.clone()).expect("wallet id should encode"),
    );
    let bound_agent_lookup = bound_agent_lookup.expect("bound wallet agent should read wallet");
    assert_eq!(bound_agent_lookup.wallet.wallet_id, wallet_b.wallet_id);
    assert_eq!(
        bound_agent_lookup.wallet.agent_principal,
        Some(wallet_b_agent)
    );

    let controller_lookup: ApiResult<GetWalletResponse> = query_call(
        &pic,
        canister_id,
        controller,
        "get_wallet",
        encode_one(wallet_b.wallet_id).expect("wallet id should encode"),
    );
    let controller_lookup =
        controller_lookup.expect_err("controller should not bypass wallet read");
    assert_eq!(controller_lookup.reason_code, "unauthorized_wallet_owner");
}

#[test]
fn user_can_list_their_own_agent_invites_with_status_filter() {
    let controller = principal(42);
    let owner = principal(10);
    let other = principal(11);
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
    let owner_wallet_id = owner_registered
        .expect("owner registration should succeed")
        .default_wallet
        .wallet_id;

    let _other_registered: ApiResult<RegisterUserResponse> = update_call(
        &pic,
        canister_id,
        other,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some("other".to_string()),
            invite_code: None,
        })
        .expect("register input should encode"),
    );

    let created_invite: ApiResult<backend::api::dto::CreateAgentInviteResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "create_agent_invite",
        encode_one(CreateAgentInviteInput {
            wallet_id: Some(owner_wallet_id),
            expected_principal: None,
            label: Some("wallet-link".to_string()),
            metadata: None,
            policy_binding: None,
            expires_at_ns: u64::MAX - 1,
        })
        .expect("create invite input should encode"),
    );
    assert!(created_invite.is_ok(), "owner should create invite");

    let owner_list_all: ApiResult<ListInvitesResponse> = query_call(
        &pic,
        canister_id,
        owner,
        "list_my_agent_invites",
        candid::encode_args((
            Option::<backend::api::dto::InviteStatus>::None,
            Option::<PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    let owner_list_all = owner_list_all.expect("owner list should succeed");
    assert_eq!(owner_list_all.total, 1);
    assert_eq!(owner_list_all.items.len(), 1);

    let owner_list_pending: ApiResult<ListInvitesResponse> = query_call(
        &pic,
        canister_id,
        owner,
        "list_my_agent_invites",
        candid::encode_args((
            Some(backend::api::dto::InviteStatus::Pending),
            Option::<PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    let owner_list_pending = owner_list_pending.expect("owner pending list should succeed");
    assert_eq!(owner_list_pending.total, 1);

    let other_list: ApiResult<ListInvitesResponse> = query_call(
        &pic,
        canister_id,
        other,
        "list_my_agent_invites",
        candid::encode_args((
            Option::<backend::api::dto::InviteStatus>::None,
            Option::<PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    let other_list = other_list.expect("other list should succeed");
    assert_eq!(other_list.total, 0);
}

#[test]
fn wallet_owner_can_revoke_their_pending_wallet_scoped_invite() {
    let controller = principal(42);
    let owner = principal(10);
    let attacker = principal(11);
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
    let wallet_id = owner_registered
        .expect("owner registration should succeed")
        .default_wallet
        .wallet_id;

    let _attacker_registered: ApiResult<RegisterUserResponse> = update_call(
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

    let created_invite: ApiResult<backend::api::dto::CreateAgentInviteResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "create_agent_invite",
        encode_one(CreateAgentInviteInput {
            wallet_id: Some(wallet_id),
            expected_principal: None,
            label: None,
            metadata: None,
            policy_binding: None,
            expires_at_ns: u64::MAX - 1,
        })
        .expect("create invite input should encode"),
    );
    let created_invite = created_invite.expect("invite creation should succeed");

    let attacker_revoke: ApiResult<backend::api::dto::InviteStatus> = update_call(
        &pic,
        canister_id,
        attacker,
        "revoke_agent_invite",
        encode_one(created_invite.invite_id.clone()).expect("invite_id should encode"),
    );
    let attacker_revoke = attacker_revoke.expect_err("attacker should not revoke invite");
    assert_eq!(attacker_revoke.reason_code, "unauthorized_wallet_owner");

    let owner_revoke: ApiResult<backend::api::dto::InviteStatus> = update_call(
        &pic,
        canister_id,
        owner,
        "revoke_agent_invite",
        encode_one(created_invite.invite_id.clone()).expect("invite_id should encode"),
    );
    let owner_revoke = owner_revoke.expect("owner should revoke invite");
    assert_eq!(owner_revoke, backend::api::dto::InviteStatus::Revoked);

    let owner_pending: ApiResult<ListInvitesResponse> = query_call(
        &pic,
        canister_id,
        owner,
        "list_my_agent_invites",
        candid::encode_args((
            Some(backend::api::dto::InviteStatus::Pending),
            Option::<PaginationInput>::None,
        ))
        .expect("list args should encode"),
    );
    assert_eq!(owner_pending.expect("list should succeed").total, 0);
}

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
    let registered: ApiResult<RegisterUserResponse> = update_call(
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

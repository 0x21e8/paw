mod support;

use backend::api::dto::{
    ApiResult, CreatePolicyInput, CreatePolicyResponse, SubmitPolicyChangeInput,
    SubmitPolicyChangeResponse, UpdatePolicyLifecycleInput,
};
use backend::domain::approval::ApprovalDecision;
use backend::domain::policy::{ChainType, PolicyChangeStatus, PolicyLifecycleStatus};
use candid::encode_args;
use candid::encode_one;
use support::{
    allow_transfer_spec, create_policy, create_wallet, principal, register_user, setup_canister,
    update_call,
};

#[test]
fn stale_base_version_rejects_second_approval() {
    let controller = principal(42);
    let approver = principal(9);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![approver], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );

    let change_a: ApiResult<SubmitPolicyChangeResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_policy_change",
        encode_one(SubmitPolicyChangeInput {
            policy_id: policy_id.clone(),
            base_version: 1,
            proposed_spec: allow_transfer_spec(150, false),
            explanation: "raise limit a".to_string(),
        })
        .expect("change input should encode"),
    );
    let change_a = change_a.expect("first change submission should succeed");

    let change_b: ApiResult<SubmitPolicyChangeResponse> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_policy_change",
        encode_one(SubmitPolicyChangeInput {
            policy_id: policy_id.clone(),
            base_version: 1,
            proposed_spec: allow_transfer_spec(200, false),
            explanation: "raise limit b".to_string(),
        })
        .expect("change input should encode"),
    );
    let change_b = change_b.expect("second change submission should succeed");

    let approved: ApiResult<backend::domain::policy::PolicyChangeRequestRecord> = update_call(
        &pic,
        canister_id,
        approver,
        "approve_policy_change",
        encode_args((
            change_a.change_request.change_id.clone(),
            ApprovalDecision::Approve,
        ))
        .expect("approval args should encode"),
    );
    let approved = approved.expect("first approval should succeed");
    assert_eq!(approved.status, PolicyChangeStatus::Approved);

    let stale: ApiResult<backend::domain::policy::PolicyChangeRequestRecord> = update_call(
        &pic,
        canister_id,
        approver,
        "approve_policy_change",
        encode_args((
            change_b.change_request.change_id.clone(),
            ApprovalDecision::Approve,
        ))
        .expect("approval args should encode"),
    );
    let stale = stale.expect_err("second approval should fail with stale base");
    assert_eq!(stale.reason_code, "policy_change_stale_base_version");
}

#[test]
fn lifecycle_transitions_are_deterministic() {
    let controller = principal(42);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );

    let deactivated: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "deactivate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("deactivate input should encode"),
    );
    assert_eq!(
        deactivated.expect("deactivate should succeed").status,
        PolicyLifecycleStatus::Inactive
    );

    let deactivate_again: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "deactivate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("deactivate input should encode"),
    );
    let deactivate_err = deactivate_again.expect_err("already inactive should fail");
    assert_eq!(
        deactivate_err.reason_code,
        format!("policy_already_inactive::{policy_id}")
    );

    let activated: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "activate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("activate input should encode"),
    );
    assert_eq!(
        activated.expect("activate should succeed").status,
        PolicyLifecycleStatus::Active
    );

    let activate_again: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "activate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("activate input should encode"),
    );
    let activate_err = activate_again.expect_err("already active should fail");
    assert_eq!(
        activate_err.reason_code,
        format!("policy_already_active::{policy_id}")
    );
}

#[test]
fn non_owner_cannot_submit_policy_change() {
    let controller = principal(42);
    let owner = principal(7);
    let attacker = principal(88);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );

    let response: ApiResult<SubmitPolicyChangeResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "submit_policy_change",
        encode_one(SubmitPolicyChangeInput {
            policy_id,
            base_version: 1,
            proposed_spec: allow_transfer_spec(1_000, false),
            explanation: "not owner".to_string(),
        })
        .expect("change input should encode"),
    );

    let err = response.expect_err("non-owner must fail");
    assert_eq!(err.reason_code, "unauthorized_policy_owner");
}

#[test]
fn delegated_agent_creates_inactive_policy_and_cannot_change_lifecycle() {
    let controller = principal(42);
    let owner = principal(7);
    let delegated_agent = principal(11);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let _owner_registration = register_user(&pic, canister_id, owner);
    let _linked_wallet = create_wallet(&pic, canister_id, owner, delegated_agent, "owner-wallet");

    let created: ApiResult<CreatePolicyResponse> = update_call(
        &pic,
        canister_id,
        delegated_agent,
        "create_policy",
        encode_one(CreatePolicyInput {
            owner_id: owner,
            chain_type: ChainType::Evm,
            spec: allow_transfer_spec(250, false),
        })
        .expect("create policy input should encode"),
    );
    let created = created.expect("delegated policy creation should succeed");
    assert_eq!(created.head.status, PolicyLifecycleStatus::Inactive);
    assert_eq!(created.head.created_by, delegated_agent);
    assert!(created.head.created_by_delegated_agent);
    assert!(created.version.created_by_delegated_agent);

    let activate_by_delegate: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        delegated_agent,
        "activate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: created.head.policy_id.clone(),
        })
        .expect("activate input should encode"),
    );
    assert_eq!(
        activate_by_delegate
            .expect_err("delegated agent must not activate policy")
            .reason_code,
        "unauthorized_policy_owner"
    );

    let deactivate_by_delegate: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        delegated_agent,
        "deactivate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: created.head.policy_id.clone(),
        })
        .expect("deactivate input should encode"),
    );
    assert_eq!(
        deactivate_by_delegate
            .expect_err("delegated agent must not deactivate policy")
            .reason_code,
        "unauthorized_policy_owner"
    );
}

#[test]
fn non_delegated_actor_cannot_create_policy_for_owner() {
    let controller = principal(42);
    let owner = principal(7);
    let attacker = principal(88);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let _owner_registration = register_user(&pic, canister_id, owner);

    let response: ApiResult<CreatePolicyResponse> = update_call(
        &pic,
        canister_id,
        attacker,
        "create_policy",
        encode_one(CreatePolicyInput {
            owner_id: owner,
            chain_type: ChainType::Evm,
            spec: allow_transfer_spec(100, false),
        })
        .expect("create policy input should encode"),
    );

    let err = response.expect_err("non-delegated creator must fail");
    assert_eq!(err.reason_code, "unauthorized_policy_creator");
}

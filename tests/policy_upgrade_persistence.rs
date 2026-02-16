use std::time::Duration;

mod support;

use backend::api::dto::{
    ApiResult, GetRequestResponse, PaginationInput, SubmitAgentWalletRequestInput,
};
use backend::config::RuntimeConfigInput;
use backend::domain::policy::{
    AggregationRule, ConditionOperator, PolicyAction, PolicyCondition, PolicyRule, PolicySpec,
};
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one, Principal};
use pocket_ic::{ErrorCode, PocketIc};
use support::{
    bind_wallet_policy, create_policy, principal, query_call, register_agent,
    register_user_and_create_wallet, setup_canister, transfer_intent, update_call, wasm_module,
};

fn policy_with_window(limit: u128) -> PolicySpec {
    PolicySpec {
        rules: vec![PolicyRule {
            id: "allow_transfer".to_string(),
            method: "eth_sendTransaction".to_string(),
            action: PolicyAction::Allow,
            require_approval: false,
            conditions: vec![PolicyCondition {
                field_source: backend::domain::policy::FieldSource::Tx,
                field: "amount".to_string(),
                operator: ConditionOperator::Lte,
                value: backend::domain::policy::ConditionValue::Nat(10_000),
            }],
        }],
        condition_sets: vec![],
        aggregations: vec![AggregationRule {
            id: "hourly_sum".to_string(),
            metric: "sum(tx.amount)".to_string(),
            window_seconds: 3600,
            group_by: vec![],
            filters: vec![],
            limit,
        }],
    }
}

fn upgrade_with_retry(pic: &PocketIc, canister_id: Principal, controller: Principal) {
    let upgrade_args =
        encode_one(Option::<RuntimeConfigInput>::None).expect("post-upgrade args should encode");
    let mut last_err = None;
    for _ in 0..5 {
        match pic.upgrade_canister(
            canister_id,
            wasm_module().clone(),
            upgrade_args.clone(),
            Some(controller),
        ) {
            Ok(()) => return,
            Err(err) => {
                if err.error_code != ErrorCode::CanisterInstallCodeRateLimited {
                    panic!("upgrade should succeed: {err:?}");
                }
                last_err = Some(err);
                pic.advance_time(Duration::from_secs(120));
                pic.tick();
            }
        }
    }

    panic!("upgrade should succeed after retry: {last_err:?}");
}

#[test]
fn policy_binding_and_window_state_survive_upgrade() {
    let controller = principal(42);
    let approver = principal(9);
    let agent_principal = principal(1);
    let owner = agent_principal;
    let (pic, canister_id) = setup_canister(vec![approver], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        policy_with_window(100),
    );
    let _agent = register_agent(&pic, canister_id, controller, agent_principal);
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
    );
    let binding = bind_wallet_policy(
        &pic,
        canister_id,
        agent_principal,
        &wallet.wallet_id,
        vec![policy_id.clone()],
    );

    let first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(50, "0x1111111111111111111111111111111111111111"),
            explanation: "pre-upgrade".to_string(),
            dedup_key: Some("upgrade-window-pre".to_string()),
        })
        .expect("submit input should encode"),
    );
    assert_eq!(
        first.expect("pre-upgrade request should pass").status,
        RequestStatus::Approved
    );

    upgrade_with_retry(&pic, canister_id, controller);

    let policy: ApiResult<backend::domain::policy::PolicyHead> = query_call(
        &pic,
        canister_id,
        owner,
        "get_policy",
        encode_one(policy_id.clone()).expect("policy id should encode"),
    );
    let policy = policy.expect("policy should persist after upgrade");
    assert_eq!(policy.policy_id, policy_id);
    assert_eq!(policy.active_version, 1);

    let version: ApiResult<backend::domain::policy::PolicyVersionRecord> = query_call(
        &pic,
        canister_id,
        owner,
        "get_policy_version",
        encode_args((policy.policy_id.clone(), Option::<u64>::None))
            .expect("get policy version args should encode"),
    );
    let version = version.expect("policy version should persist after upgrade");
    assert_eq!(version.version, 1);
    assert_eq!(version.spec.rules.len(), 1);

    let persisted_binding: ApiResult<backend::domain::policy::WalletPolicyBinding> = query_call(
        &pic,
        canister_id,
        controller,
        "get_wallet_policy_binding",
        encode_one(wallet.wallet_id.clone()).expect("wallet id should encode"),
    );
    assert_eq!(
        persisted_binding
            .expect("binding should persist")
            .policy_ids,
        binding.policy_ids
    );

    let second: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id,
            intent: transfer_intent(60, "0x1111111111111111111111111111111111111111"),
            explanation: "post-upgrade".to_string(),
            dedup_key: Some("upgrade-window-post".to_string()),
        })
        .expect("submit input should encode"),
    );
    let err = second.expect_err("window reservation should persist and still enforce cap");
    assert_eq!(err.reason_code, "policy_default_deny");
}

#[test]
fn upgrade_decode_failure_preserves_state_and_allows_recovery_upgrade() {
    let controller = principal(42);
    let approver = principal(9);
    let agent_principal = principal(1);
    let owner = agent_principal;
    let (pic, canister_id) = setup_canister(vec![approver], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        policy_with_window(1_000),
    );
    let _agent = register_agent(&pic, canister_id, controller, agent_principal);
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
    );
    let binding = bind_wallet_policy(
        &pic,
        canister_id,
        agent_principal,
        &wallet.wallet_id,
        vec![policy_id.clone()],
    );

    let first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(50, "0x1111111111111111111111111111111111111111"),
            explanation: "pre-decode-fail-upgrade".to_string(),
            dedup_key: Some("upgrade-decode-fail-pre".to_string()),
        })
        .expect("submit input should encode"),
    );
    let first = first.expect("request should pass before upgrade failure");

    let failed_upgrade = pic.upgrade_canister(
        canister_id,
        wasm_module().clone(),
        vec![0x01, 0x02, 0x03],
        Some(controller),
    );
    assert!(
        failed_upgrade.is_err(),
        "upgrade with invalid candid args should fail decode"
    );

    let policy_after_failure: ApiResult<backend::domain::policy::PolicyHead> = query_call(
        &pic,
        canister_id,
        owner,
        "get_policy",
        encode_one(policy_id.clone()).expect("policy id should encode"),
    );
    assert!(
        policy_after_failure.is_ok(),
        "policy head should remain readable after failed upgrade"
    );

    let binding_after_failure: ApiResult<backend::domain::policy::WalletPolicyBinding> = query_call(
        &pic,
        canister_id,
        controller,
        "get_wallet_policy_binding",
        encode_one(wallet.wallet_id.clone()).expect("wallet id should encode"),
    );
    assert_eq!(
        binding_after_failure
            .expect("binding should survive failed upgrade")
            .policy_ids,
        binding.policy_ids
    );

    let request_after_failure: ApiResult<GetRequestResponse> = query_call(
        &pic,
        canister_id,
        controller,
        "get_request",
        encode_args((first.request_id.clone(), Option::<PaginationInput>::None))
            .expect("get_request args should encode"),
    );
    assert!(
        request_after_failure.is_ok(),
        "request should remain readable after failed upgrade"
    );

    upgrade_with_retry(&pic, canister_id, controller);

    let policy_after_recovery: ApiResult<backend::domain::policy::PolicyHead> = query_call(
        &pic,
        canister_id,
        owner,
        "get_policy",
        encode_one(policy_id).expect("policy id should encode"),
    );
    assert!(
        policy_after_recovery.is_ok(),
        "policy head should remain readable after recovery upgrade"
    );
}

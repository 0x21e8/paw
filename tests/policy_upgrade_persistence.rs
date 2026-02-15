use std::time::Duration;

mod support;

use backend::api::dto::{ApiResult, SubmitAgentWalletRequestInput};
use backend::domain::policy::{
    AggregationRule, ConditionOperator, PolicyAction, PolicyCondition, PolicyRule, PolicySpec,
};
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one, Principal};
use pocket_ic::{ErrorCode, PocketIc};
use support::{
    bind_agent_policy, create_policy, principal, query_call, register_agent, setup_canister,
    transfer_intent, update_call, wasm_module,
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
    let mut last_err = None;
    for _ in 0..5 {
        match pic.upgrade_canister(canister_id, wasm_module().clone(), vec![], Some(controller)) {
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
    let owner = principal(7);
    let agent_principal = principal(1);
    let (pic, canister_id) = setup_canister(vec![approver], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        policy_with_window(100),
    );
    let agent = register_agent(&pic, canister_id, controller, agent_principal);
    let binding = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &agent.agent_id,
        vec![policy_id.clone()],
    );

    let first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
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

    let persisted_binding: ApiResult<backend::domain::policy::AgentPolicyBinding> = query_call(
        &pic,
        canister_id,
        controller,
        "get_agent_policy_binding",
        encode_one(agent.agent_id.clone()).expect("agent id should encode"),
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
            intent: transfer_intent(60, "0x1111111111111111111111111111111111111111"),
            explanation: "post-upgrade".to_string(),
            dedup_key: Some("upgrade-window-post".to_string()),
        })
        .expect("submit input should encode"),
    );
    let err = second.expect_err("window reservation should persist and still enforce cap");
    assert_eq!(err.reason_code, "policy_default_deny");
}

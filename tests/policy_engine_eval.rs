mod support;

use backend::api::dto::{ApiResult, SimulatePolicyDecisionInput};
use backend::domain::policy::PolicyDecision;
use candid::encode_one;
use support::{
    allow_transfer_spec, create_policy, deny_transfer_to_spec, principal, query_call,
    setup_canister, transfer_intent,
};

#[test]
fn deny_precedence_overrides_allow() {
    let controller = principal(42);
    let approver = principal(9);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![approver], controller);

    let allow_policy = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(1_000, false),
    );
    let deny_policy = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        deny_transfer_to_spec("0x9999999999999999999999999999999999999999"),
    );

    let response: ApiResult<backend::domain::policy::PolicyExplain> = query_call(
        &pic,
        canister_id,
        owner,
        "simulate_policy_decision",
        encode_one(SimulatePolicyDecisionInput {
            policy_ids: vec![allow_policy.clone(), deny_policy.clone()],
            method: "eth_sendTransaction".to_string(),
            intent: transfer_intent(100, "0x9999999999999999999999999999999999999999"),
        })
        .expect("simulate input should encode"),
    );
    let explain = response.expect("simulation should succeed");

    assert_eq!(explain.decision, PolicyDecision::Deny);
    assert_eq!(
        explain.reason_code,
        format!("policy_deny::{deny_policy}::deny_to")
    );
    assert_eq!(explain.evaluated_policies, vec![allow_policy, deny_policy]);
}

#[test]
fn default_deny_when_no_policy_matches() {
    let controller = principal(42);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let allow_policy = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(10, false),
    );

    let response: ApiResult<backend::domain::policy::PolicyExplain> = query_call(
        &pic,
        canister_id,
        owner,
        "simulate_policy_decision",
        encode_one(SimulatePolicyDecisionInput {
            policy_ids: vec![allow_policy],
            method: "eth_sendTransaction".to_string(),
            intent: transfer_intent(11, "0x1111111111111111111111111111111111111111"),
        })
        .expect("simulate input should encode"),
    );

    let explain = response.expect("simulation should succeed");
    assert_eq!(explain.decision, PolicyDecision::Deny);
    assert_eq!(explain.reason_code, "policy_default_deny");
}

#[test]
fn allow_with_require_approval_escalates() {
    let controller = principal(42);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, true),
    );

    let response: ApiResult<backend::domain::policy::PolicyExplain> = query_call(
        &pic,
        canister_id,
        owner,
        "simulate_policy_decision",
        encode_one(SimulatePolicyDecisionInput {
            policy_ids: vec![policy_id],
            method: "eth_sendTransaction".to_string(),
            intent: transfer_intent(20, "0x1111111111111111111111111111111111111111"),
        })
        .expect("simulate input should encode"),
    );

    let explain = response.expect("simulation should succeed");
    assert_eq!(explain.decision, PolicyDecision::Escalate);
    assert_eq!(
        explain.reason_code,
        "policy_escalate::allow_requires_approval"
    );
}

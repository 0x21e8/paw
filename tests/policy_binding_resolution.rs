mod support;

use backend::api::dto::{ApiResult, SubmitAgentWalletRequestInput, UpdatePolicyLifecycleInput};
use backend::domain::request::RequestStatus;
use candid::encode_one;
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, deny_transfer_to_spec, principal,
    register_agent, setup_canister, transfer_intent, update_call,
};

#[test]
fn unbound_agent_is_rejected_fail_closed() {
    let controller = principal(42);
    let agent_principal = principal(1);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let _policy = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );

    let agent = register_agent(&pic, canister_id, controller, agent_principal);

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "unbound should fail".to_string(),
            dedup_key: Some("binding-unbound".to_string()),
        })
        .expect("submit input should encode"),
    );

    let err = submit.expect_err("unbound agent should fail");
    assert_eq!(
        err.reason_code,
        format!("policy_binding_not_found::{}", agent.agent_id)
    );
}

#[test]
fn multi_policy_ordering_evaluates_in_binding_order() {
    let controller = principal(42);
    let agent_principal = principal(1);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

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

    let agent = register_agent(&pic, canister_id, controller, agent_principal);
    let _binding = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &agent.agent_id,
        vec![allow_policy.clone(), deny_policy.clone()],
    );

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            intent: transfer_intent(20, "0x9999999999999999999999999999999999999999"),
            explanation: "deny should win".to_string(),
            dedup_key: Some("binding-order".to_string()),
        })
        .expect("submit input should encode"),
    );
    let submit = submit.expect("submission should succeed deterministically");

    assert_eq!(submit.status, RequestStatus::Rejected);
    assert_eq!(
        submit.policy_explain.reason_code,
        format!("policy_deny::{deny_policy}::deny_to")
    );
    assert_eq!(
        submit.policy_explain.evaluated_policies,
        vec![allow_policy, deny_policy]
    );
}

#[test]
fn inactive_policy_cannot_be_bound_or_evaluated() {
    let controller = principal(42);
    let agent_principal = principal(1);
    let owner = principal(7);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );
    let agent = register_agent(&pic, canister_id, controller, agent_principal);

    let _: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "deactivate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("deactivate input should encode"),
    );

    let bind_inactive: ApiResult<backend::domain::policy::AgentPolicyBinding> = update_call(
        &pic,
        canister_id,
        controller,
        "set_agent_policy_binding",
        encode_one(backend::api::dto::SetAgentPolicyBindingInput {
            agent_id: agent.agent_id.clone(),
            policy_ids: vec![policy_id.clone()],
        })
        .expect("binding input should encode"),
    );
    let bind_err = bind_inactive.expect_err("inactive policy cannot be bound");
    assert_eq!(
        bind_err.reason_code,
        format!("policy_inactive::{policy_id}")
    );

    let _: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "activate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("activate input should encode"),
    );

    let _binding = bind_agent_policy(
        &pic,
        canister_id,
        controller,
        &agent.agent_id,
        vec![policy_id.clone()],
    );

    let _: ApiResult<backend::domain::policy::PolicyHead> = update_call(
        &pic,
        canister_id,
        owner,
        "deactivate_policy",
        encode_one(UpdatePolicyLifecycleInput {
            policy_id: policy_id.clone(),
        })
        .expect("deactivate input should encode"),
    );

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "inactive eval".to_string(),
            dedup_key: Some("binding-inactive-eval".to_string()),
        })
        .expect("submit input should encode"),
    );
    let err = submit.expect_err("inactive policy should fail closed on evaluation");
    assert_eq!(err.reason_code, format!("policy_inactive::{policy_id}"));
}

mod support;

use backend::api::dto::{
    ApiResult, CreateAgentInput, CreateAgentResponse, SubmitAgentWalletRequestInput,
    SubmitX402PaymentRequestInput, UpdatePolicyLifecycleInput,
};
use backend::domain::approval::ApprovalDecision;
use backend::domain::audit::ReasonCode;
use backend::domain::policy::PolicyDecision;
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one};
use support::{
    allow_transfer_spec, bind_wallet_policy, create_policy, deny_transfer_to_spec, principal,
    query_call, register_agent, register_user_and_create_wallet, setup_canister, transfer_intent,
    update_call,
};

#[test]
fn unbound_agent_defaults_to_owner_approval() {
    let controller = principal(42);
    let agent_principal = principal(1);
    let owner = agent_principal;
    let configured_approver = principal(9);
    let (pic, canister_id) = setup_canister(vec![configured_approver], controller);

    let _agent = register_agent(&pic, canister_id, controller, agent_principal);
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
    );

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "unbound should fail".to_string(),
            dedup_key: Some("binding-unbound".to_string()),
        })
        .expect("submit input should encode"),
    );

    let submit = submit.expect("unbound wallet should default to owner approval");
    assert_eq!(submit.status, RequestStatus::PendingApproval);
    assert_eq!(submit.policy_decision, PolicyDecision::Escalate);
    assert_eq!(
        submit.policy_explain.reason_code,
        ReasonCode::POLICY_DEFAULT_OWNER_APPROVAL
    );
    assert!(submit.policy_explain.evaluated_policies.is_empty());

    let configured_approver_result: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        configured_approver,
        "submit_request_approval",
        encode_args((submit.request_id.clone(), ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        configured_approver_result
            .expect_err("configured approver must not approve default owner approval")
            .reason_code,
        ReasonCode::UNAUTHORIZED_APPROVER
    );

    let owner_approved: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_request_approval",
        encode_args((submit.request_id, ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        owner_approved.expect("wallet owner should approve default owner approval"),
        RequestStatus::Approved
    );
}

#[test]
fn unbound_x402_request_defaults_to_owner_approval() {
    let controller = principal(42);
    let agent_principal = principal(1);
    let owner = agent_principal;
    let configured_approver = principal(9);
    let (pic, canister_id) = setup_canister(vec![configured_approver], controller);

    let _agent = register_agent(&pic, canister_id, controller, agent_principal);
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
    );

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_x402_payment_request",
        encode_one(SubmitX402PaymentRequestInput {
            wallet_id: wallet.wallet_id,
            resource_origin: "https://api.example.com".to_string(),
            payment_required_header: r#"{"x402Version":2,"accepts":[{"scheme":"exact","network":"eip155:8453","amount":"100","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"0x1111111111111111111111111111111111111111","maxTimeoutSeconds":30}]}"#.to_string(),
            facilitator_url: "https://facilitator.example".to_string(),
            explanation: "unbound x402 defaults to owner approval".to_string(),
            dedup_key: Some("binding-unbound-x402".to_string()),
        })
        .expect("submit x402 input should encode"),
    );

    let submit = submit.expect("unbound x402 should default to owner approval");
    assert_eq!(submit.status, RequestStatus::PendingApproval);
    assert_eq!(submit.policy_decision, PolicyDecision::Escalate);
    assert_eq!(
        submit.policy_explain.reason_code,
        ReasonCode::POLICY_DEFAULT_OWNER_APPROVAL
    );
    assert!(submit.policy_explain.evaluated_policies.is_empty());

    let configured_approver_result: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        configured_approver,
        "submit_request_approval",
        encode_args((submit.request_id.clone(), ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        configured_approver_result
            .expect_err("configured approver must not approve default x402 owner approval")
            .reason_code,
        ReasonCode::UNAUTHORIZED_APPROVER
    );

    let owner_approved: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        owner,
        "submit_request_approval",
        encode_args((submit.request_id, ApprovalDecision::Approve))
            .expect("approval args should encode"),
    );
    assert_eq!(
        owner_approved.expect("wallet owner should approve default x402 owner approval"),
        RequestStatus::Approved
    );
}

#[test]
fn multi_policy_ordering_evaluates_in_binding_order() {
    let controller = principal(42);
    let agent_principal = principal(1);
    let owner = agent_principal;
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

    let _agent = register_agent(&pic, canister_id, controller, agent_principal);
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
    );
    let _binding = bind_wallet_policy(
        &pic,
        canister_id,
        agent_principal,
        &wallet.wallet_id,
        vec![allow_policy.clone(), deny_policy.clone()],
    );

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id,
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
    let owner = agent_principal;
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );
    let _agent = register_agent(&pic, canister_id, controller, agent_principal);
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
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

    let bind_inactive: ApiResult<backend::domain::policy::WalletPolicyBinding> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "set_wallet_policy_binding",
        encode_one(backend::api::dto::SetWalletPolicyBindingInput {
            wallet_id: wallet.wallet_id.clone(),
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

    let _binding = bind_wallet_policy(
        &pic,
        canister_id,
        agent_principal,
        &wallet.wallet_id,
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
            wallet_id: wallet.wallet_id,
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "inactive eval".to_string(),
            dedup_key: Some("binding-inactive-eval".to_string()),
        })
        .expect("submit input should encode"),
    );
    let err = submit.expect_err("inactive policy should fail closed on evaluation");
    assert_eq!(err.reason_code, format!("policy_inactive::{policy_id}"));
}

#[test]
fn legacy_agent_policy_binding_input_requires_explicit_wallet_binding() {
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
        allow_transfer_spec(100, false),
    );

    let create: ApiResult<CreateAgentResponse> = update_call(
        &pic,
        canister_id,
        controller,
        "create_agent",
        encode_one(CreateAgentInput {
            principal: agent_principal,
            label: "legacy-binding".to_string(),
            metadata: None,
            policy_binding: Some(policy_id.clone()),
        })
        .expect("create input should encode"),
    );
    let created = create.expect("agent creation should succeed");
    let wallet = register_user_and_create_wallet(
        &pic,
        canister_id,
        agent_principal,
        agent_principal,
        "agent-wallet",
    );

    assert_eq!(
        created.agent.policy_binding, None,
        "legacy per-agent policy field should no longer be authoritative"
    );

    let binding: ApiResult<backend::domain::policy::WalletPolicyBinding> = query_call(
        &pic,
        canister_id,
        agent_principal,
        "get_wallet_policy_binding",
        encode_one(wallet.wallet_id.clone()).expect("wallet id should encode"),
    );
    assert_eq!(
        binding
            .expect_err("wallet binding should not be created from legacy agent field")
            .reason_code,
        format!("policy_binding_not_found::{}", wallet.wallet_id)
    );

    let explicit_binding: ApiResult<backend::domain::policy::WalletPolicyBinding> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "set_wallet_policy_binding",
        encode_one(backend::api::dto::SetWalletPolicyBindingInput {
            wallet_id: wallet.wallet_id.clone(),
            policy_ids: vec![policy_id.clone()],
        })
        .expect("binding input should encode"),
    );
    assert_eq!(
        explicit_binding
            .expect("explicit wallet binding should succeed")
            .policy_ids,
        vec![policy_id.clone()]
    );

    let submit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id,
            intent: transfer_intent(10, "0x1111111111111111111111111111111111111111"),
            explanation: "legacy mapped".to_string(),
            dedup_key: Some("legacy-mapped-binding".to_string()),
        })
        .expect("submit input should encode"),
    );
    assert_eq!(
        submit.expect("submission should use mapped binding").status,
        RequestStatus::Approved
    );
}

#[test]
fn get_wallet_policy_binding_allows_owner_and_bound_agent_but_rejects_controller() {
    let controller = principal(42);
    let owner = principal(10);
    let bound_agent = principal(11);
    let (pic, canister_id) = setup_canister(vec![principal(9)], controller);

    let policy_id = create_policy(
        &pic,
        canister_id,
        controller,
        owner,
        allow_transfer_spec(100, false),
    );
    let wallet = register_user_and_create_wallet(&pic, canister_id, owner, bound_agent, "wallet");
    let expected_binding =
        bind_wallet_policy(&pic, canister_id, owner, &wallet.wallet_id, vec![policy_id]);

    let owner_binding: ApiResult<backend::domain::policy::WalletPolicyBinding> = query_call(
        &pic,
        canister_id,
        owner,
        "get_wallet_policy_binding",
        encode_one(wallet.wallet_id.clone()).expect("wallet id should encode"),
    );
    assert_eq!(
        owner_binding
            .expect("owner should read wallet policy binding")
            .policy_ids,
        expected_binding.policy_ids
    );

    let bound_agent_binding: ApiResult<backend::domain::policy::WalletPolicyBinding> = query_call(
        &pic,
        canister_id,
        bound_agent,
        "get_wallet_policy_binding",
        encode_one(wallet.wallet_id.clone()).expect("wallet id should encode"),
    );
    assert_eq!(
        bound_agent_binding
            .expect("bound wallet agent should read wallet policy binding")
            .policy_ids,
        expected_binding.policy_ids
    );

    let controller_binding: ApiResult<backend::domain::policy::WalletPolicyBinding> = query_call(
        &pic,
        canister_id,
        controller,
        "get_wallet_policy_binding",
        encode_one(wallet.wallet_id).expect("wallet id should encode"),
    );
    assert_eq!(
        controller_binding
            .expect_err("controller should not bypass wallet policy binding access")
            .reason_code,
        "unauthorized_wallet_owner"
    );
}

use std::time::Duration;

mod support;

use backend::api::dto::{
    ApiResult, BuildSignedEvmTransactionInput, BuildX402PaymentHeaderInput,
    BuildX402PaymentHeaderResponse, GetRequestResponse, ListPendingApprovalsResponse,
    ListWalletsResponse, PaginationInput, SubmitAgentWalletRequestInput,
    SubmitTxFinalityCallbackInput, SubmitTxHashCallbackInput, SubmitX402PaymentRequestInput,
    SubmitX402PaymentResultInput, X402CapabilityInput, X402PaymentFailureSource, X402PaymentResult,
};
use backend::config::{FacilitatorCapabilityEntryInput, RuntimeConfigInput};
use backend::domain::approval::ApprovalDecision;
use backend::domain::audit::AuditEventType;
use backend::domain::execution::{BuildSignedEvmTransactionResponse, TxFinalityStatus};
use backend::domain::policy::{
    ConditionOperator, ConditionValue, FieldSource, PolicyAction, PolicyCondition, PolicyDecision,
    PolicyRule, PolicySpec,
};
use backend::domain::request::RequestStatus;
use backend::domain::x402::X402Capability;
use candid::{encode_args, encode_one, Principal};
use pocket_ic::PocketIc;
use support::{
    allow_transfer_spec, bind_wallet_policy, create_policy, deny_transfer_to_spec, principal,
    query_call, register_agent, register_user_and_create_wallet, setup_canister_with_config,
    transfer_intent, update_call,
};

fn valid_payment_required(network: &str, pay_to: &str, amount: &str, scheme: &str) -> String {
    format!(
        r#"{{"x402Version":2,"accepts":[{{"scheme":"{scheme}","network":"{network}","amount":"{amount}","asset":"0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48","payTo":"{pay_to}","maxTimeoutSeconds":30}}]}}"#
    )
}

struct E2eEnv {
    pic: PocketIc,
    canister_id: Principal,
    controller: Principal,
    agent: Principal,
    attacker: Principal,
}

impl E2eEnv {
    fn new() -> Self {
        Self::new_with_config(None)
    }

    fn new_with_config(config: Option<RuntimeConfigInput>) -> Self {
        let controller = principal(42);
        let agent = principal(1);
        let attacker = principal(88);
        let mut runtime_config = config.unwrap_or_default();
        if runtime_config.require_signup_invite_code.is_none() {
            runtime_config.require_signup_invite_code = Some(false);
        }
        let (pic, canister_id) =
            setup_canister_with_config(vec![], controller, Some(runtime_config));

        Self {
            pic,
            canister_id,
            controller,
            agent,
            attacker,
        }
    }

    fn register_agent_with_policies(&self, policy_ids: Vec<String>) {
        let _agent_record =
            register_agent(&self.pic, self.canister_id, self.controller, self.agent);
        let wallet = register_user_and_create_wallet(
            &self.pic,
            self.canister_id,
            self.agent,
            self.agent,
            "agent-wallet",
        );
        let _binding = bind_wallet_policy(
            &self.pic,
            self.canister_id,
            self.agent,
            &wallet.wallet_id,
            policy_ids,
        );
    }

    fn seed_auto_approve_policy_binding(&self) {
        let policy_id = create_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            self.agent,
            allow_transfer_spec(1_000, false),
        );
        self.register_agent_with_policies(vec![policy_id]);
    }

    fn seed_escalation_policy_binding(&self) {
        let policy_id = create_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            self.agent,
            allow_transfer_spec(1_000, true),
        );
        self.register_agent_with_policies(vec![policy_id]);
    }

    fn submit_request_approval(
        &self,
        caller: Principal,
        request_id: &str,
    ) -> ApiResult<RequestStatus> {
        self.submit_request_approval_decision(caller, request_id, ApprovalDecision::Approve)
    }

    fn submit_request_approval_decision(
        &self,
        caller: Principal,
        request_id: &str,
        decision: ApprovalDecision,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.pic,
            self.canister_id,
            caller,
            "submit_request_approval",
            encode_args((request_id.to_string(), decision)).expect("approval args should encode"),
        )
    }

    fn submit_tx_hash(
        &self,
        caller: Principal,
        request_id: &str,
        tx_hash: &str,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.pic,
            self.canister_id,
            caller,
            "submit_tx_hash_callback",
            encode_one(SubmitTxHashCallbackInput {
                request_id: request_id.to_string(),
                tx_hash: tx_hash.to_string(),
            })
            .expect("tx hash input should encode"),
        )
    }

    fn submit_confirmed_finality(
        &self,
        caller: Principal,
        request_id: &str,
        block_number: u64,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.pic,
            self.canister_id,
            caller,
            "submit_tx_finality_callback",
            encode_one(SubmitTxFinalityCallbackInput {
                request_id: request_id.to_string(),
                status: TxFinalityStatus::Confirmed,
                block_number: Some(block_number),
                reason: None,
            })
            .expect("finality input should encode"),
        )
    }

    fn list_pending_approvals(&self) -> ListPendingApprovalsResponse {
        query_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "list_pending_approvals",
            encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
        )
    }

    fn get_request(&self, request_id: &str) -> GetRequestResponse {
        let response: ApiResult<GetRequestResponse> = query_call(
            &self.pic,
            self.canister_id,
            self.controller,
            "get_request",
            encode_args((request_id.to_string(), Option::<PaginationInput>::None))
                .expect("get_request args should encode"),
        );
        response.expect("request should exist")
    }

    fn get_request_paginated(
        &self,
        request_id: &str,
        pagination: Option<PaginationInput>,
    ) -> GetRequestResponse {
        let response: ApiResult<GetRequestResponse> = query_call(
            &self.pic,
            self.canister_id,
            self.controller,
            "get_request",
            encode_args((request_id.to_string(), pagination))
                .expect("get_request args should encode"),
        );
        response.expect("request should exist")
    }

    fn advance_time_seconds(&self, seconds: u64) {
        self.pic.advance_time(Duration::from_secs(seconds));
        self.pic.tick();
    }

    fn agent_driver(&self) -> AgentDriver<'_> {
        AgentDriver { env: self }
    }
}

struct AgentDriver<'a> {
    env: &'a E2eEnv,
}

impl AgentDriver<'_> {
    fn wallet_id(&self) -> String {
        let wallets: ListWalletsResponse = query_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "list_my_wallets",
            encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
        );
        wallets
            .items
            .first()
            .map(|wallet| wallet.wallet_id.clone())
            .expect("agent wallet should exist")
    }

    fn submit_transfer(
        &self,
        amount: u128,
        to: &str,
        dedup_key: &str,
    ) -> ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> {
        update_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "submit_agent_wallet_request",
            encode_one(SubmitAgentWalletRequestInput {
                wallet_id: self.wallet_id(),
                intent: transfer_intent(amount, to),
                explanation: "e2e request".to_string(),
                dedup_key: Some(dedup_key.to_string()),
            })
            .expect("submit request input should encode"),
        )
    }

    fn build_signed_evm_transaction(
        &self,
        request_id: &str,
    ) -> ApiResult<BuildSignedEvmTransactionResponse> {
        update_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "build_signed_evm_transaction",
            encode_one(BuildSignedEvmTransactionInput {
                request_id: request_id.to_string(),
                nonce: "1".to_string(),
                gas_limit: "21000".to_string(),
                max_fee_per_gas: "1000000000".to_string(),
                max_priority_fee_per_gas: "100000000".to_string(),
            })
            .expect("sign tx input should encode"),
        )
    }

    fn submit_x402_request(
        &self,
        resource_origin: &str,
        payment_required_header: String,
        facilitator_url: &str,
        dedup_key: &str,
    ) -> ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> {
        update_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "submit_x402_payment_request",
            encode_one(SubmitX402PaymentRequestInput {
                wallet_id: self.wallet_id(),
                resource_origin: resource_origin.to_string(),
                payment_required_header,
                facilitator_url: facilitator_url.to_string(),
                explanation: "e2e x402 request".to_string(),
                dedup_key: Some(dedup_key.to_string()),
            })
            .expect("x402 submit input should encode"),
        )
    }

    fn build_x402_payment_header(
        &self,
        request_id: &str,
        facilitator_url: &str,
        supported_capabilities: Vec<X402CapabilityInput>,
        nonce: &str,
    ) -> ApiResult<BuildX402PaymentHeaderResponse> {
        update_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "build_x402_payment_header",
            encode_one(BuildX402PaymentHeaderInput {
                request_id: request_id.to_string(),
                facilitator_url: facilitator_url.to_string(),
                supported_capabilities,
                nonce: nonce.to_string(),
            })
            .expect("x402 header input should encode"),
        )
    }

    fn submit_x402_payment_result(
        &self,
        request_id: &str,
        result: X402PaymentResult,
        payment_response: Option<&str>,
        failure_source: Option<X402PaymentFailureSource>,
        failure_detail: Option<&str>,
        submission_id: &str,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "submit_x402_payment_result",
            encode_one(SubmitX402PaymentResultInput {
                request_id: request_id.to_string(),
                result,
                payment_response: payment_response.map(|value| value.to_string()),
                failure_source,
                failure_detail: failure_detail.map(|value| value.to_string()),
                submission_id: submission_id.to_string(),
            })
            .expect("x402 result input should encode"),
        )
    }
}

#[test]
fn e2e_v1_v2_escalate_approve_spoof_rejected_then_confirmed() {
    let env = E2eEnv::new();
    env.seed_escalation_policy_binding();

    let agent = env.agent_driver();
    let submitted = agent
        .submit_transfer(
            90,
            "0x1111111111111111111111111111111111111111",
            "e2e-escalate-path",
        )
        .expect("escalating request submission should succeed");

    assert_eq!(submitted.status, RequestStatus::PendingApproval);
    assert_eq!(submitted.policy_decision, PolicyDecision::Escalate);
    assert_eq!(
        submitted.policy_explain.reason_code,
        "policy_escalate::allow_requires_approval"
    );

    let pending_before_approval = env.list_pending_approvals();
    assert_eq!(pending_before_approval.total, 1);
    assert_eq!(pending_before_approval.items.len(), 1);
    assert_eq!(
        pending_before_approval.items[0].request_id,
        submitted.request_id
    );

    let unauthorized_approval = env
        .submit_request_approval(env.attacker, &submitted.request_id)
        .expect_err("non-approver must not approve");
    assert_eq!(unauthorized_approval.reason_code, "unauthorized_approver");

    let approved = env
        .submit_request_approval(env.agent, &submitted.request_id)
        .expect("wallet owner should approve pending request");
    assert_eq!(approved, RequestStatus::Approved);

    let pending_after_approval = env.list_pending_approvals();
    assert_eq!(pending_after_approval.total, 0);
    assert!(pending_after_approval.items.is_empty());

    let signed = agent
        .build_signed_evm_transaction(&submitted.request_id)
        .expect("approved request should produce signed transaction");
    assert_eq!(signed.status, RequestStatus::Processing);
    assert!(
        signed.signed_tx.raw_tx_hex.starts_with("0x02"),
        "raw tx should be EIP-1559 typed tx bytes"
    );

    let tx_hash = "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let spoofed_callback = env
        .submit_tx_hash(env.attacker, &submitted.request_id, tx_hash)
        .expect_err("callback spoof must be rejected");
    assert_eq!(spoofed_callback.reason_code, "unauthorized_callback_caller");

    let hash_status = env
        .submit_tx_hash(env.agent, &submitted.request_id, tx_hash)
        .expect("agent callback should record tx hash");
    assert_eq!(hash_status, RequestStatus::Processing);

    let final_status = env
        .submit_confirmed_finality(env.agent, &submitted.request_id, 9001)
        .expect("confirmed finality should succeed");
    assert_eq!(final_status, RequestStatus::Confirmed);

    let request_view = env.get_request(&submitted.request_id);
    assert_eq!(request_view.request.status, RequestStatus::Confirmed);
    assert_eq!(request_view.request.tx_hash.as_deref(), Some(tx_hash));
    assert_eq!(request_view.request.terminal_block_number, Some(9001));
    assert!(request_view.request.spend_hold_released_at_ns.is_some());

    let reason_codes = request_view
        .audit_events
        .iter()
        .map(|event| event.reason_code.clone())
        .collect::<Vec<_>>();

    for expected_reason in [
        "request_created",
        "policy_escalate::allow_requires_approval",
        "approval_approved",
        "signed_evm_transaction_built",
        "tx_hash_recorded",
        "tx_finality_confirmed",
        "spend_hold_reserved",
        "spend_hold_released",
        "unauthorized_approver",
        "unauthorized_callback_caller",
    ] {
        assert!(
            reason_codes.iter().any(|value| value == expected_reason),
            "missing audit reason code: {expected_reason}"
        );
    }

    let transition_statuses = request_view
        .audit_events
        .iter()
        .filter(|event| event.event_type == AuditEventType::StatusTransition)
        .filter_map(|event| event.to_status.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        transition_statuses,
        vec![
            RequestStatus::PendingApproval,
            RequestStatus::Approved,
            RequestStatus::Processing,
            RequestStatus::Confirmed
        ]
    );

    assert!(request_view.audit_events.iter().any(|event| {
        event.event_type == AuditEventType::AuthorizationRejected
            && event.reason_code == "unauthorized_approver"
    }));
    assert!(request_view.audit_events.iter().any(|event| {
        event.event_type == AuditEventType::AuthorizationRejected
            && event.reason_code == "unauthorized_callback_caller"
    }));
}

#[test]
fn e2e_v1_auto_approve_then_confirmed() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_transfer(
            75,
            "0x1111111111111111111111111111111111111111",
            "e2e-auto-approve",
        )
        .expect("auto-approved request should succeed");
    assert_eq!(submitted.status, RequestStatus::Approved);
    assert_eq!(submitted.policy_decision, PolicyDecision::AutoApprove);
    assert_eq!(
        submitted.policy_explain.reason_code,
        "policy_allow::matched"
    );
    assert_eq!(env.list_pending_approvals().total, 0);

    let signed = agent
        .build_signed_evm_transaction(&submitted.request_id)
        .expect("approved request should be signable");
    assert_eq!(signed.status, RequestStatus::Processing);

    let tx_hash = "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let hash_status = env
        .submit_tx_hash(env.agent, &submitted.request_id, tx_hash)
        .expect("tx hash callback should pass");
    assert_eq!(hash_status, RequestStatus::Processing);

    let final_status = env
        .submit_confirmed_finality(env.agent, &submitted.request_id, 101)
        .expect("confirmed finality should pass");
    assert_eq!(final_status, RequestStatus::Confirmed);

    let request_view = env.get_request(&submitted.request_id);
    assert_eq!(request_view.request.status, RequestStatus::Confirmed);
    assert!(request_view.request.spend_hold_released_at_ns.is_some());
    assert_eq!(request_view.request.tx_hash.as_deref(), Some(tx_hash));
}

#[test]
fn e2e_v1_escalate_reject_path() {
    let env = E2eEnv::new();
    env.seed_escalation_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_transfer(
            80,
            "0x1111111111111111111111111111111111111111",
            "e2e-escalate-reject",
        )
        .expect("escalating request should be accepted");
    assert_eq!(submitted.status, RequestStatus::PendingApproval);

    let rejected = env
        .submit_request_approval_decision(
            env.agent,
            &submitted.request_id,
            ApprovalDecision::Reject,
        )
        .expect("wallet owner rejection should succeed");
    assert_eq!(rejected, RequestStatus::Rejected);
    assert_eq!(env.list_pending_approvals().total, 0);

    let request_view = env.get_request(&submitted.request_id);
    assert_eq!(request_view.request.status, RequestStatus::Rejected);
    assert_eq!(request_view.request.spend_hold_released_at_ns, None);
    assert!(request_view
        .audit_events
        .iter()
        .any(|event| event.reason_code == "approval_rejected"));
}

#[test]
fn e2e_v2_dedup_and_tx_hash_replay_rejected() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let first = agent
        .submit_transfer(
            90,
            "0x1111111111111111111111111111111111111111",
            "e2e-dedup",
        )
        .expect("first request should pass");
    let duplicate = agent
        .submit_transfer(
            90,
            "0x1111111111111111111111111111111111111111",
            "e2e-dedup",
        )
        .expect_err("duplicate dedup key should fail");
    assert_eq!(duplicate.reason_code, "duplicate_dedup_key");

    let second = agent
        .submit_transfer(
            91,
            "0x1111111111111111111111111111111111111111",
            "e2e-dedup-2",
        )
        .expect("second unique request should pass");

    let _: ApiResult<BuildSignedEvmTransactionResponse> =
        agent.build_signed_evm_transaction(&first.request_id);
    let _: ApiResult<BuildSignedEvmTransactionResponse> =
        agent.build_signed_evm_transaction(&second.request_id);

    let shared_hash = "0xcccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    let first_hash = env
        .submit_tx_hash(env.agent, &first.request_id, shared_hash)
        .expect("first tx hash should pass");
    assert_eq!(first_hash, RequestStatus::Processing);

    let second_hash = env
        .submit_tx_hash(env.agent, &second.request_id, shared_hash)
        .expect_err("tx hash replay should fail");
    assert_eq!(second_hash.reason_code, "replay_tx_hash");

    let second_view = env.get_request(&second.request_id);
    assert_eq!(second_view.request.status, RequestStatus::Processing);
    assert!(second_view.audit_events.iter().any(|event| {
        event.event_type == AuditEventType::ReplayRejected && event.reason_code == "replay_tx_hash"
    }));
}

#[test]
fn e2e_v3_x402_http_402_retry_paid_and_delivered() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-happy",
        )
        .expect("x402 request should succeed");
    assert_eq!(submitted.status, RequestStatus::Approved);
    assert_eq!(submitted.policy_decision, PolicyDecision::AutoApprove);

    let header = agent
        .build_x402_payment_header(
            &submitted.request_id,
            "https://facilitator.example",
            vec![X402CapabilityInput {
                scheme: "exact".to_string(),
                network: "eip155:8453".to_string(),
            }],
            "x402-happy-nonce",
        )
        .expect("x402 payment header should build");
    assert_eq!(header.status, RequestStatus::SignedPaymentPayload);
    assert!(header
        .payment_header
        .starts_with("PAYMENT-SIGNATURE: x402v2:"));

    let result = agent
        .submit_x402_payment_result(
            &submitted.request_id,
            X402PaymentResult::PaidAndDelivered,
            Some(r#"{"status":"ok"}"#),
            None,
            None,
            "x402-happy-submission",
        )
        .expect("x402 payment result should pass");
    assert_eq!(result, RequestStatus::PaidAndDelivered);

    let request_view = env.get_request(&submitted.request_id);
    assert_eq!(request_view.request.status, RequestStatus::PaidAndDelivered);
    assert!(request_view.request.spend_hold_released_at_ns.is_some());
    for expected_reason in [
        "x402_payment_header_built",
        "x402_payment_header_submitted",
        "x402_paid_and_delivered",
    ] {
        assert!(request_view
            .audit_events
            .iter()
            .any(|event| event.reason_code == expected_reason));
    }
}

#[test]
fn e2e_v3_x402_signing_endpoint_rejects_and_header_flow_still_works() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-signing-isolation",
        )
        .expect("x402 request should succeed");
    assert_eq!(submitted.status, RequestStatus::Approved);

    let sign_err = agent
        .build_signed_evm_transaction(&submitted.request_id)
        .expect_err("x402 request must be rejected by tx signing endpoint");
    assert_eq!(
        sign_err.reason_code,
        "invalid_transition::approved_processing"
    );

    let header = agent
        .build_x402_payment_header(
            &submitted.request_id,
            "https://facilitator.example",
            vec![X402CapabilityInput {
                scheme: "exact".to_string(),
                network: "eip155:8453".to_string(),
            }],
            "x402-isolation-nonce",
        )
        .expect("x402 payment header should still build");
    assert_eq!(header.status, RequestStatus::SignedPaymentPayload);
}

#[test]
fn e2e_v3_x402_policy_deny_pay_to() {
    let env = E2eEnv::new();
    let deny_to = "0x9999999999999999999999999999999999999999";
    let allow_policy_id = create_policy(
        &env.pic,
        env.canister_id,
        env.controller,
        env.agent,
        allow_transfer_spec(1_000, false),
    );
    let deny_policy_id = create_policy(
        &env.pic,
        env.canister_id,
        env.controller,
        env.agent,
        deny_transfer_to_spec(deny_to),
    );
    env.register_agent_with_policies(vec![allow_policy_id, deny_policy_id.clone()]);

    let agent = env.agent_driver();
    let submitted = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required("eip155:8453", deny_to, "100", "exact"),
            "https://facilitator.example",
            "e2e-x402-deny-payto",
        )
        .expect("x402 request should be recorded");

    assert_eq!(submitted.status, RequestStatus::Rejected);
    assert_eq!(submitted.policy_decision, PolicyDecision::Deny);
    assert_eq!(
        submitted.policy_explain.reason_code,
        format!("policy_deny::{deny_policy_id}::deny_to")
    );
}

#[test]
fn e2e_v3_x402_policy_reads_x402_context_fields() {
    let env = E2eEnv::new();
    let x402_policy_id = create_policy(
        &env.pic,
        env.canister_id,
        env.controller,
        env.agent,
        PolicySpec {
            rules: vec![PolicyRule {
                id: "allow_x402_route".to_string(),
                method: "eth_sendTransaction".to_string(),
                action: PolicyAction::Allow,
                require_approval: false,
                conditions: vec![
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "resource_origin".to_string(),
                        operator: ConditionOperator::Eq,
                        value: ConditionValue::Text("https://api.example.com".to_string()),
                    },
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "network".to_string(),
                        operator: ConditionOperator::Eq,
                        value: ConditionValue::Text("eip155:8453".to_string()),
                    },
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "asset".to_string(),
                        operator: ConditionOperator::Eq,
                        value: ConditionValue::Text(
                            "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string(),
                        ),
                    },
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "pay_to".to_string(),
                        operator: ConditionOperator::Eq,
                        value: ConditionValue::Text(
                            "0x1111111111111111111111111111111111111111".to_string(),
                        ),
                    },
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "amount".to_string(),
                        operator: ConditionOperator::Lte,
                        value: ConditionValue::Nat(100),
                    },
                ],
            }],
            condition_sets: vec![],
            aggregations: vec![],
        },
    );
    env.register_agent_with_policies(vec![x402_policy_id.clone()]);

    let agent = env.agent_driver();
    let x402 = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-policy-fields",
        )
        .expect("x402 request should match x402 policy");
    assert_eq!(x402.status, RequestStatus::Approved);
    assert_eq!(x402.policy_decision, PolicyDecision::AutoApprove);

    let non_x402 = agent
        .submit_transfer(
            100,
            "0x1111111111111111111111111111111111111111",
            "e2e-x402-policy-fail-closed",
        )
        .expect("non-x402 request should be recorded");
    assert_eq!(non_x402.status, RequestStatus::Rejected);
    assert_eq!(non_x402.policy_explain.reason_code, "policy_default_deny");
    assert_eq!(
        non_x402.policy_explain.failed_conditions,
        vec!["allow_x402_route::x402.resource_origin::eq".to_string()]
    );
}

#[test]
fn e2e_v3_x402_unsupported_network_or_scheme() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let unsupported_network = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "solana:mainnet",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-network",
        )
        .expect_err("unsupported network should fail");
    assert_eq!(unsupported_network.reason_code, "x402_unsupported_network");

    let unsupported_scheme = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "upto",
            ),
            "https://facilitator.example",
            "e2e-x402-scheme",
        )
        .expect_err("unsupported scheme should fail");
    assert_eq!(unsupported_scheme.reason_code, "x402_unsupported_scheme");
}

#[test]
fn e2e_v3_x402_network_allowlist_is_environment_configurable() {
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        allowed_x402_networks: Some(vec!["eip155:1".to_string()]),
        ..RuntimeConfigInput::default()
    }));
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let blocked = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-config-blocked",
        )
        .expect_err("network outside configured allowlist should fail");
    assert_eq!(blocked.reason_code, "x402_unsupported_network");

    let allowed = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:1",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-config-allowed",
        )
        .expect("configured network should pass");
    assert_eq!(allowed.status, RequestStatus::Approved);
}

#[test]
fn e2e_v3_x402_replayed_submission_rejected() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-replay",
        )
        .expect("x402 request should succeed");

    let _: ApiResult<BuildX402PaymentHeaderResponse> = agent.build_x402_payment_header(
        &submitted.request_id,
        "https://facilitator.example",
        vec![X402CapabilityInput {
            scheme: "exact".to_string(),
            network: "eip155:8453".to_string(),
        }],
        "x402-replay-nonce",
    );

    let first = agent
        .submit_x402_payment_result(
            &submitted.request_id,
            X402PaymentResult::PaymentFailed,
            Some(r#"{"error":"transport"}"#),
            Some(X402PaymentFailureSource::ProtectedResource),
            Some("transport"),
            "x402-replay-submission",
        )
        .expect("first x402 result should succeed");
    assert_eq!(first, RequestStatus::PaymentFailed);

    let replay = agent
        .submit_x402_payment_result(
            &submitted.request_id,
            X402PaymentResult::PaymentFailed,
            Some(r#"{"error":"transport"}"#),
            Some(X402PaymentFailureSource::ProtectedResource),
            Some("transport"),
            "x402-replay-submission",
        )
        .expect_err("replayed x402 submission id should fail");
    assert_eq!(replay.reason_code, "x402_result_replay");
}

#[test]
fn e2e_get_request_audit_events_are_paginated_with_total_count() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_transfer(
            42,
            "0x1111111111111111111111111111111111111111",
            "e2e-audit-pagination",
        )
        .expect("request should be created");

    for index in 0..60 {
        let replay = env
            .submit_tx_hash(
                env.attacker,
                &submitted.request_id,
                &format!("0x{index:064x}"),
            )
            .expect_err("attacker callback should fail");
        assert_eq!(replay.reason_code, "unauthorized_callback_caller");
    }

    let default_view = env.get_request(&submitted.request_id);
    assert_eq!(default_view.audit_events.len(), 50);
    assert!(default_view.audit_events_total > 50);

    let all_view = env.get_request_paginated(
        &submitted.request_id,
        Some(PaginationInput {
            offset: Some(0),
            limit: Some(500),
        }),
    );
    assert_eq!(
        all_view.audit_events_total as usize,
        all_view.audit_events.len()
    );

    let page = env.get_request_paginated(
        &submitted.request_id,
        Some(PaginationInput {
            offset: Some(10),
            limit: Some(5),
        }),
    );
    assert_eq!(page.audit_events_total, all_view.audit_events_total);
    assert_eq!(page.audit_events, all_view.audit_events[10..15].to_vec());

    let overflow = env.get_request_paginated(
        &submitted.request_id,
        Some(PaginationInput {
            offset: Some(10_000),
            limit: Some(5),
        }),
    );
    assert!(overflow.audit_events.is_empty());
    assert_eq!(overflow.audit_events_total, all_view.audit_events_total);
}

#[test]
fn e2e_non_x402_size_limits_use_utf8_byte_boundaries() {
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        max_explanation_bytes: Some(4),
        max_dedup_key_bytes: Some(16),
        max_client_provided_id_bytes: Some(24),
        ..RuntimeConfigInput::default()
    }));
    env.seed_auto_approve_policy_binding();
    let wallet_id = env.agent_driver().wallet_id();

    let ok: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet_id.clone(),
            intent: transfer_intent(1, "0x1111111111111111111111111111111111111111"),
            explanation: "éé".to_string(),
            dedup_key: Some("dedup-ok".to_string()),
        })
        .expect("submit input should encode"),
    );
    assert_eq!(
        ok.expect("exact utf8-byte boundary should pass").status,
        RequestStatus::Approved
    );

    let over_limit: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id,
            intent: transfer_intent(1, "0x1111111111111111111111111111111111111111"),
            explanation: "ééé".to_string(),
            dedup_key: Some("dedup-over".to_string()),
        })
        .expect("submit input should encode"),
    );
    let err = over_limit.expect_err("utf8 byte overflow should fail");
    assert_eq!(err.reason_code, "input_field_too_large::explanation");

    let long_request_id = "r".repeat(32);
    let get_request: ApiResult<GetRequestResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.controller,
        "get_request",
        encode_args((long_request_id, Option::<PaginationInput>::None))
            .expect("get_request args should encode"),
    );
    let too_long_err = get_request.expect_err("oversized request_id should fail");
    assert_eq!(
        too_long_err.reason_code,
        "input_field_too_large::request_id"
    );
}

#[test]
fn e2e_agent_rate_limit_rejects_burst_then_resets_after_window() {
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        max_requests_per_minute_per_agent: Some(1),
        max_active_requests_per_agent: Some(10),
        ..RuntimeConfigInput::default()
    }));
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let first = agent
        .submit_transfer(
            5,
            "0x1111111111111111111111111111111111111111",
            "e2e-rate-first",
        )
        .expect("first request should pass");
    assert_eq!(first.status, RequestStatus::Approved);

    let second = agent
        .submit_transfer(
            6,
            "0x1111111111111111111111111111111111111111",
            "e2e-rate-second",
        )
        .expect_err("burst request should be throttled");
    assert_eq!(
        second.reason_code,
        "agent_usage_limit_exceeded::rate_per_minute"
    );

    env.advance_time_seconds(61);

    let third = agent
        .submit_transfer(
            7,
            "0x1111111111111111111111111111111111111111",
            "e2e-rate-third",
        )
        .expect("window reset should allow request");
    assert_eq!(third.status, RequestStatus::Approved);
}

#[test]
fn e2e_agent_active_request_limit_rejects_new_requests() {
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        max_requests_per_minute_per_agent: Some(50),
        max_active_requests_per_agent: Some(1),
        ..RuntimeConfigInput::default()
    }));
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let first = agent
        .submit_transfer(
            5,
            "0x1111111111111111111111111111111111111111",
            "e2e-active-first",
        )
        .expect("first request should pass");
    assert_eq!(first.status, RequestStatus::Approved);

    let second = agent
        .submit_transfer(
            6,
            "0x1111111111111111111111111111111111111111",
            "e2e-active-second",
        )
        .expect_err("active request ceiling should reject");
    assert_eq!(
        second.reason_code,
        "agent_usage_limit_exceeded::active_requests"
    );
}

#[test]
fn e2e_rate_limited_sign_attempt_is_audited() {
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        max_requests_per_minute_per_agent: Some(1),
        max_active_requests_per_agent: Some(10),
        ..RuntimeConfigInput::default()
    }));
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_transfer(
            10,
            "0x1111111111111111111111111111111111111111",
            "e2e-rate-sign",
        )
        .expect("request should pass");

    let throttled = agent
        .build_signed_evm_transaction(&submitted.request_id)
        .expect_err("signing should be throttled by rate limit");
    assert_eq!(
        throttled.reason_code,
        "agent_usage_limit_exceeded::rate_per_minute"
    );

    let request_view = env.get_request(&submitted.request_id);
    assert!(request_view
        .audit_events
        .iter()
        .any(|event| event.reason_code == "agent_usage_limit_exceeded::rate_per_minute"));
}

#[test]
fn e2e_v3_spoofed_supported_capabilities_cannot_bypass_trusted_registry() {
    let env = E2eEnv::new_with_config(Some(RuntimeConfigInput {
        facilitator_capabilities: Some(vec![FacilitatorCapabilityEntryInput {
            url: "https://facilitator.example".to_string(),
            capabilities: vec![X402Capability {
                scheme: "exact".to_string(),
                network: "eip155:1".to_string(),
            }],
        }]),
        ..RuntimeConfigInput::default()
    }));
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_x402_request(
            "https://api.example.com",
            valid_payment_required(
                "eip155:8453",
                "0x1111111111111111111111111111111111111111",
                "100",
                "exact",
            ),
            "https://facilitator.example",
            "e2e-x402-trusted-caps",
        )
        .expect("x402 request should succeed");

    let spoofed = agent
        .build_x402_payment_header(
            &submitted.request_id,
            "https://facilitator.example",
            vec![X402CapabilityInput {
                scheme: "exact".to_string(),
                network: "eip155:8453".to_string(),
            }],
            "x402-trusted-caps",
        )
        .expect_err("caller-provided capabilities must not bypass trusted registry");
    assert_eq!(spoofed.reason_code, "x402_facilitator_capability_mismatch");
}

#[test]
fn e2e_request_list_recoverability_checks_wallet_scope_and_pagination() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();
    let wallet_id = agent.wallet_id();

    let first = agent
        .submit_transfer(
            2,
            "0x1111111111111111111111111111111111111111",
            "request-list-1",
        )
        .expect("first recovery request should submit");
    let second = agent
        .submit_transfer(
            3,
            "0x1111111111111111111111111111111111111111",
            "request-list-2",
        )
        .expect("second recovery request should submit");

    let listed_full: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(10),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_full = listed_full.expect("wallet request list should succeed");
    assert_eq!(listed_full.total, 2);
    assert_eq!(listed_full.items.len(), 2);
    assert!(listed_full
        .items
        .iter()
        .any(|request| request.id == first.request_id));
    assert!(listed_full
        .items
        .iter()
        .any(|request| request.id == second.request_id));
    assert!(listed_full
        .items
        .iter()
        .any(|request| request.dedup_key.as_deref() == Some("request-list-1")));
    assert!(listed_full
        .items
        .iter()
        .any(|request| request.dedup_key.as_deref() == Some("request-list-2")));

    let listed_page_one: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_page_one = listed_page_one.expect("wallet request list should succeed");
    let listed_page_two: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(1),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_page_two = listed_page_two.expect("wallet request list should succeed");

    assert_eq!(listed_page_one.total, 2);
    assert_eq!(listed_page_two.total, 2);
    assert_eq!(listed_page_one.items.len(), 1);
    assert_eq!(listed_page_two.items.len(), 1);
    assert_ne!(
        listed_page_one.items[0].id, listed_page_two.items[0].id,
        "pagination must preserve distinct entries"
    );

    let unauthorized: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.attacker,
        "list_wallet_requests",
        encode_args((wallet_id, None::<PaginationInput>)).expect("list args should encode"),
    );
    let unauthorized = unauthorized.expect_err("unbound principal should not list wallet requests");
    assert_eq!(unauthorized.reason_code, "unauthorized_wallet_owner");
}

#[test]
fn e2e_request_resume_reentry_is_safe_after_callbacks() {
    let env = E2eEnv::new();
    env.seed_auto_approve_policy_binding();
    let agent = env.agent_driver();

    let submitted = agent
        .submit_transfer(
            5,
            "0x1111111111111111111111111111111111111111",
            "resume-replay-safe",
        )
        .expect("request submission should pass");
    assert_eq!(submitted.status, RequestStatus::Approved);

    let request_before = env.get_request_paginated(
        &submitted.request_id,
        Some(PaginationInput {
            offset: Some(0),
            limit: Some(1),
        }),
    );
    assert_eq!(request_before.request.id, submitted.request_id);
    assert!(request_before.audit_events.len() <= 1);

    let signed = agent
        .build_signed_evm_transaction(&submitted.request_id)
        .expect("approved request should be signable");
    assert_eq!(signed.status, RequestStatus::Processing);

    let request_after_sign = env.get_request(&submitted.request_id).request;
    assert_eq!(request_after_sign.status, RequestStatus::Processing);

    let tx_hash = "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let hash_status = env
        .submit_tx_hash(env.agent, &submitted.request_id, tx_hash)
        .expect("hash callback should be accepted once");
    assert_eq!(hash_status, RequestStatus::Processing);

    let hash_replay = env
        .submit_tx_hash(env.agent, &submitted.request_id, tx_hash)
        .expect_err("hash replay should be deterministic");
    assert!(
        matches!(
            hash_replay.reason_code.as_str(),
            "replay_tx_hash" | "tx_hash_already_recorded"
        ),
        "unexpected replay reason: {}",
        hash_replay.reason_code
    );

    let finality_status = env
        .submit_confirmed_finality(env.agent, &submitted.request_id, 777)
        .expect("finality callback should reach terminal state");
    assert_eq!(finality_status, RequestStatus::Confirmed);

    let finality_replay = env
        .submit_confirmed_finality(env.agent, &submitted.request_id, 778)
        .expect_err("terminal finality callback replay should not mutate");
    assert!(!finality_replay.reason_code.is_empty());

    let request_after_finality = env.get_request_paginated(
        &submitted.request_id,
        Some(PaginationInput {
            offset: Some(0),
            limit: Some(2),
        }),
    );
    assert_eq!(
        request_after_finality.request.status,
        RequestStatus::Confirmed
    );

    let listed: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            agent.wallet_id(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(10),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed = listed.expect("request list should return existing request");
    assert!(listed
        .items
        .iter()
        .any(|item| item.id == submitted.request_id));
    assert!(listed
        .items
        .iter()
        .any(|item| item.dedup_key.as_deref() == Some("resume-replay-safe")));
}

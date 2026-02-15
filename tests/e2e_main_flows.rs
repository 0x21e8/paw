mod support;

use backend::api::dto::{
    ApiResult, BuildX402PaymentHeaderInput, BuildX402PaymentHeaderResponse, GetRequestResponse,
    ListPendingApprovalsResponse, PaginationInput, SubmitAgentWalletRequestInput,
    SubmitTxFinalityCallbackInput, SubmitTxHashCallbackInput, SubmitX402PaymentRequestInput,
    SubmitX402PaymentResultInput, X402CapabilityInput, X402PaymentFailureSource, X402PaymentResult,
};
use backend::domain::approval::ApprovalDecision;
use backend::domain::audit::AuditEventType;
use backend::domain::execution::{GetSignedPayloadResponse, TxFinalityStatus};
use backend::domain::policy::PolicyDecision;
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one, Principal};
use pocket_ic::PocketIc;
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, deny_transfer_to_spec, principal,
    query_call, register_agent, setup_canister, transfer_intent, update_call,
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
    approver: Principal,
    owner: Principal,
    agent: Principal,
    attacker: Principal,
}

impl E2eEnv {
    fn new() -> Self {
        let controller = principal(42);
        let approver = principal(9);
        let owner = principal(7);
        let agent = principal(1);
        let attacker = principal(88);
        let (pic, canister_id) = setup_canister(vec![approver], controller);

        Self {
            pic,
            canister_id,
            controller,
            approver,
            owner,
            agent,
            attacker,
        }
    }

    fn register_agent_with_policies(&self, policy_ids: Vec<String>) {
        let agent_record = register_agent(&self.pic, self.canister_id, self.controller, self.agent);
        let _binding = bind_agent_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            &agent_record.agent_id,
            policy_ids,
        );
    }

    fn seed_auto_approve_policy_binding(&self) {
        let policy_id = create_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            self.owner,
            allow_transfer_spec(1_000, false),
        );
        self.register_agent_with_policies(vec![policy_id]);
    }

    fn seed_escalation_policy_binding(&self) {
        let policy_id = create_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            self.owner,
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
            self.approver,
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
            encode_one(request_id.to_string()).expect("request id should encode"),
        );
        response.expect("request should exist")
    }

    fn agent_driver(&self) -> AgentDriver<'_> {
        AgentDriver { env: self }
    }
}

struct AgentDriver<'a> {
    env: &'a E2eEnv,
}

impl AgentDriver<'_> {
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
                intent: transfer_intent(amount, to),
                explanation: "e2e request".to_string(),
                dedup_key: Some(dedup_key.to_string()),
            })
            .expect("submit request input should encode"),
        )
    }

    fn get_signed_payload(&self, request_id: &str) -> ApiResult<GetSignedPayloadResponse> {
        update_call(
            &self.env.pic,
            self.env.canister_id,
            self.env.agent,
            "get_signed_payload",
            encode_one(request_id.to_string()).expect("request id should encode"),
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
        .submit_request_approval(env.approver, &submitted.request_id)
        .expect("approver should approve pending request");
    assert_eq!(approved, RequestStatus::Approved);

    let pending_after_approval = env.list_pending_approvals();
    assert_eq!(pending_after_approval.total, 0);
    assert!(pending_after_approval.items.is_empty());

    let signed = agent
        .get_signed_payload(&submitted.request_id)
        .expect("approved request should produce signed payload");
    assert_eq!(signed.status, RequestStatus::Processing);
    assert!(
        signed.signed_payload.signature_hex.starts_with("0x"),
        "signature should be hex-encoded"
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
        "signed_payload_issued",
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
        .get_signed_payload(&submitted.request_id)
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
            env.approver,
            &submitted.request_id,
            ApprovalDecision::Reject,
        )
        .expect("approver rejection should succeed");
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

    let _: ApiResult<GetSignedPayloadResponse> = agent.get_signed_payload(&first.request_id);
    let _: ApiResult<GetSignedPayloadResponse> = agent.get_signed_payload(&second.request_id);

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
fn e2e_v3_x402_policy_deny_pay_to() {
    let env = E2eEnv::new();
    let deny_to = "0x9999999999999999999999999999999999999999";
    let allow_policy_id = create_policy(
        &env.pic,
        env.canister_id,
        env.controller,
        env.owner,
        allow_transfer_spec(1_000, false),
    );
    let deny_policy_id = create_policy(
        &env.pic,
        env.canister_id,
        env.controller,
        env.owner,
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

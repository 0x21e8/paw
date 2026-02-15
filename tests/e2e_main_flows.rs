mod support;

use backend::api::dto::{
    ApiResult, GetRequestResponse, ListPendingApprovalsResponse, PaginationInput,
    SubmitAgentWalletRequestInput, SubmitTxFinalityCallbackInput, SubmitTxHashCallbackInput,
};
use backend::domain::approval::ApprovalDecision;
use backend::domain::audit::AuditEventType;
use backend::domain::execution::{GetSignedPayloadResponse, TxFinalityStatus};
use backend::domain::policy::PolicyDecision;
use backend::domain::request::RequestStatus;
use candid::{encode_args, encode_one, Principal};
use pocket_ic::PocketIc;
use support::{
    allow_transfer_spec, bind_agent_policy, create_policy, principal, query_call, register_agent,
    setup_canister, transfer_intent, update_call,
};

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

    fn seed_escalation_policy_binding(&self) {
        let policy_id = create_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            self.owner,
            allow_transfer_spec(1_000, true),
        );
        let agent_record = register_agent(&self.pic, self.canister_id, self.controller, self.agent);
        let _binding = bind_agent_policy(
            &self.pic,
            self.canister_id,
            self.controller,
            &agent_record.agent_id,
            vec![policy_id],
        );
    }

    fn submit_request_approval(
        &self,
        caller: Principal,
        request_id: &str,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.pic,
            self.canister_id,
            caller,
            "submit_request_approval",
            encode_args((request_id.to_string(), ApprovalDecision::Approve))
                .expect("approval args should encode"),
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

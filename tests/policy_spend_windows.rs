mod support;

use backend::api::dto::{
    ApiResult, BuildSignedEvmTransactionInput, ControllerCancelRequestInput,
    SubmitAgentWalletRequestInput, SubmitTxFinalityCallbackInput, SubmitTxHashCallbackInput,
};
use backend::domain::execution::{BuildSignedEvmTransactionResponse, TxFinalityStatus};
use backend::domain::policy::{
    AggregationRule, ConditionOperator, PolicyAction, PolicyCondition, PolicyRule, PolicySpec,
};
use backend::domain::request::RequestStatus;
use candid::encode_one;
use support::{
    bind_wallet_policy, create_policy, principal, register_agent, register_user_and_create_wallet,
    setup_canister, transfer_intent, update_call,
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

#[test]
fn window_limit_blocks_then_releases_after_terminal_failure() {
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
    let _binding = bind_wallet_policy(
        &pic,
        canister_id,
        agent_principal,
        &wallet.wallet_id,
        vec![policy_id],
    );

    let first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(70, "0x1111111111111111111111111111111111111111"),
            explanation: "first".to_string(),
            dedup_key: Some("window-first".to_string()),
        })
        .expect("submit input should encode"),
    );
    let first = first.expect("first request should pass");
    assert_eq!(first.status, RequestStatus::Approved);

    let second: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(40, "0x1111111111111111111111111111111111111111"),
            explanation: "second".to_string(),
            dedup_key: Some("window-second".to_string()),
        })
        .expect("submit input should encode"),
    );
    let second_err = second.expect_err("second request should exceed spend window");
    assert_eq!(second_err.reason_code, "policy_default_deny");

    let _: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        controller,
        "controller_cancel_request",
        encode_one(ControllerCancelRequestInput {
            request_id: first.request_id,
            reason: Some("release hold".to_string()),
        })
        .expect("cancel input should encode"),
    );

    let retry: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id,
            intent: transfer_intent(40, "0x1111111111111111111111111111111111111111"),
            explanation: "retry".to_string(),
            dedup_key: Some("window-retry".to_string()),
        })
        .expect("submit input should encode"),
    );

    assert_eq!(
        retry.expect("retry should succeed after release").status,
        RequestStatus::Approved
    );
}

#[test]
fn settled_amounts_remain_counted_within_window() {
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
    let _binding = bind_wallet_policy(
        &pic,
        canister_id,
        agent_principal,
        &wallet.wallet_id,
        vec![policy_id],
    );

    let first: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id.clone(),
            intent: transfer_intent(70, "0x1111111111111111111111111111111111111111"),
            explanation: "first".to_string(),
            dedup_key: Some("window-settle-first".to_string()),
        })
        .expect("submit input should encode"),
    );
    let first = first.expect("first request should pass");

    let _: ApiResult<BuildSignedEvmTransactionResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "build_signed_evm_transaction",
        encode_one(BuildSignedEvmTransactionInput {
            request_id: first.request_id.clone(),
            nonce: "1".to_string(),
            gas_limit: "21000".to_string(),
            max_fee_per_gas: "1000000000".to_string(),
            max_priority_fee_per_gas: "100000000".to_string(),
        })
        .expect("request id should encode"),
    );

    let _: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_tx_hash_callback",
        encode_one(SubmitTxHashCallbackInput {
            request_id: first.request_id.clone(),
            tx_hash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_string(),
        })
        .expect("hash input should encode"),
    );

    let _: ApiResult<RequestStatus> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_tx_finality_callback",
        encode_one(SubmitTxFinalityCallbackInput {
            request_id: first.request_id,
            status: TxFinalityStatus::Confirmed,
            block_number: Some(1),
            reason: None,
        })
        .expect("finality input should encode"),
    );

    let second: ApiResult<backend::api::dto::SubmitAgentWalletRequestResponse> = update_call(
        &pic,
        canister_id,
        agent_principal,
        "submit_agent_wallet_request",
        encode_one(SubmitAgentWalletRequestInput {
            wallet_id: wallet.wallet_id,
            intent: transfer_intent(40, "0x1111111111111111111111111111111111111111"),
            explanation: "second".to_string(),
            dedup_key: Some("window-settle-second".to_string()),
        })
        .expect("submit input should encode"),
    );

    let second_err = second.expect_err("settled amount should still count in active window");
    assert_eq!(second_err.reason_code, "policy_default_deny");
}

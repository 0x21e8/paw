use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::execution::TxContext;
use crate::domain::request::X402PaymentContext;

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ChainType {
    Evm,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PolicyAction {
    Allow,
    Deny,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum FieldSource {
    Tx,
    X402,
    System,
    Aggregation,
}

impl FieldSource {
    fn as_reason_fragment(&self) -> &'static str {
        match self {
            Self::Tx => "tx",
            Self::X402 => "x402",
            Self::System => "system",
            Self::Aggregation => "aggregation",
        }
    }
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ConditionOperator {
    Eq,
    In,
    NotIn,
    Lte,
    Gte,
}

impl ConditionOperator {
    fn as_reason_fragment(&self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::In => "in",
            Self::NotIn => "not_in",
            Self::Lte => "lte",
            Self::Gte => "gte",
        }
    }
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ConditionValue {
    Text(String),
    Nat(u128),
    TextList(Vec<String>),
    ConditionSetRef(String),
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicyCondition {
    pub field_source: FieldSource,
    pub field: String,
    pub operator: ConditionOperator,
    pub value: ConditionValue,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicyRule {
    pub id: String,
    pub method: String,
    pub action: PolicyAction,
    pub require_approval: bool,
    pub conditions: Vec<PolicyCondition>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConditionSet {
    pub id: String,
    pub values: Vec<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AggregationFilter {
    pub field: String,
    pub op: ConditionOperator,
    pub value: ConditionValue,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AggregationRule {
    pub id: String,
    pub metric: String,
    pub window_seconds: u64,
    pub group_by: Vec<String>,
    pub filters: Vec<AggregationFilter>,
    pub limit: u128,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicySpec {
    pub rules: Vec<PolicyRule>,
    pub condition_sets: Vec<ConditionSet>,
    pub aggregations: Vec<AggregationRule>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicyHead {
    pub policy_id: String,
    pub owner_id: Principal,
    pub created_by: Principal,
    pub created_by_delegated_agent: bool,
    pub chain_type: ChainType,
    pub status: PolicyLifecycleStatus,
    pub active_version: u64,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PolicyLifecycleStatus {
    Active,
    Inactive,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicyVersionRecord {
    pub policy_id: String,
    pub version: u64,
    pub spec: PolicySpec,
    pub created_by: Principal,
    pub created_by_delegated_agent: bool,
    pub created_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PolicyDecision {
    AutoApprove,
    Escalate,
    Deny,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicyExplain {
    pub decision: PolicyDecision,
    pub matched_rules: Vec<String>,
    pub failed_conditions: Vec<String>,
    pub reason_code: String,
    pub evaluated_policies: Vec<String>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PolicyChangeStatus {
    Pending,
    Approved,
    Rejected,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PolicyChangeRequestRecord {
    pub change_id: String,
    pub policy_id: String,
    pub base_version: u64,
    pub proposed_spec: PolicySpec,
    pub explanation: String,
    pub proposed_by: Principal,
    pub status: PolicyChangeStatus,
    pub decided_by: Option<Principal>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WalletPolicyBinding {
    pub wallet_id: String,
    pub policy_ids: Vec<String>,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpendWindowAggregate {
    pub key: String,
    pub amount_reserved: u128,
    pub amount_settled: u128,
    pub updated_at_ns: u64,
}

enum FieldValue {
    Text(String),
    Nat(u128),
}

pub struct PolicyEvalContext<'a> {
    pub tx: &'a TxContext,
    pub x402: Option<&'a X402PaymentContext>,
}

pub fn evaluate_policy_specs(
    method: &str,
    specs: &[(String, &PolicySpec)],
    ctx: &PolicyEvalContext<'_>,
) -> PolicyExplain {
    let mut matched_rules = Vec::new();
    let mut failed_conditions = Vec::new();
    let mut evaluated_policies = Vec::new();
    let mut saw_allow = false;
    let mut saw_escalating_allow = false;

    for (policy_id, spec) in specs {
        evaluated_policies.push(policy_id.clone());

        for rule in spec.rules.iter().filter(|r| r.method == method) {
            let matched = rule
                .conditions
                .iter()
                .all(|cond| condition_matches(cond, ctx, spec, &mut failed_conditions, &rule.id));

            if !matched {
                continue;
            }

            matched_rules.push(format!("{policy_id}::{}", rule.id));

            if rule.action == PolicyAction::Deny {
                return PolicyExplain {
                    decision: PolicyDecision::Deny,
                    matched_rules,
                    failed_conditions,
                    reason_code: format!("policy_deny::{policy_id}::{}", rule.id),
                    evaluated_policies,
                };
            }

            saw_allow = true;
            if rule.require_approval {
                saw_escalating_allow = true;
            }
        }
    }

    if saw_escalating_allow {
        return PolicyExplain {
            decision: PolicyDecision::Escalate,
            matched_rules,
            failed_conditions,
            reason_code: "policy_escalate::allow_requires_approval".to_string(),
            evaluated_policies,
        };
    }

    if saw_allow {
        return PolicyExplain {
            decision: PolicyDecision::AutoApprove,
            matched_rules,
            failed_conditions,
            reason_code: "policy_allow::matched".to_string(),
            evaluated_policies,
        };
    }

    PolicyExplain {
        decision: PolicyDecision::Deny,
        matched_rules,
        failed_conditions,
        reason_code: "policy_default_deny".to_string(),
        evaluated_policies,
    }
}

fn condition_matches(
    cond: &PolicyCondition,
    ctx: &PolicyEvalContext<'_>,
    spec: &PolicySpec,
    failed_conditions: &mut Vec<String>,
    rule_id: &str,
) -> bool {
    let Some(actual) = read_field_value(cond, ctx) else {
        failed_conditions.push(condition_failure_fragment(rule_id, cond));
        return false;
    };

    let matched = match cond.operator {
        ConditionOperator::Eq => match (&actual, &cond.value) {
            (FieldValue::Text(actual_value), ConditionValue::Text(expected)) => {
                actual_value == expected
            }
            (FieldValue::Nat(actual_value), ConditionValue::Nat(expected)) => {
                actual_value == expected
            }
            (FieldValue::Text(actual_value), ConditionValue::TextList(expected)) => {
                expected.iter().any(|value| value == actual_value)
            }
            (FieldValue::Text(actual_value), ConditionValue::ConditionSetRef(set_id)) => {
                resolve_condition_set(spec, set_id)
                    .iter()
                    .any(|value| value == actual_value)
            }
            _ => false,
        },
        ConditionOperator::In => match (&actual, &cond.value) {
            (FieldValue::Text(actual_value), ConditionValue::TextList(expected)) => {
                expected.iter().any(|value| value == actual_value)
            }
            (FieldValue::Text(actual_value), ConditionValue::ConditionSetRef(set_id)) => {
                resolve_condition_set(spec, set_id)
                    .iter()
                    .any(|value| value == actual_value)
            }
            (FieldValue::Text(actual_value), ConditionValue::Text(expected)) => {
                actual_value == expected
            }
            (FieldValue::Nat(actual_value), ConditionValue::Nat(expected)) => {
                actual_value == expected
            }
            _ => false,
        },
        ConditionOperator::NotIn => match (&actual, &cond.value) {
            (FieldValue::Text(actual_value), ConditionValue::TextList(expected)) => {
                expected.iter().all(|value| value != actual_value)
            }
            (FieldValue::Text(actual_value), ConditionValue::ConditionSetRef(set_id)) => {
                resolve_condition_set(spec, set_id)
                    .iter()
                    .all(|value| value != actual_value)
            }
            (FieldValue::Text(actual_value), ConditionValue::Text(expected)) => {
                actual_value != expected
            }
            (FieldValue::Nat(actual_value), ConditionValue::Nat(expected)) => {
                actual_value != expected
            }
            _ => false,
        },
        ConditionOperator::Lte => match (&actual, &cond.value) {
            (FieldValue::Nat(actual_value), ConditionValue::Nat(expected)) => {
                actual_value <= expected
            }
            _ => false,
        },
        ConditionOperator::Gte => match (&actual, &cond.value) {
            (FieldValue::Nat(actual_value), ConditionValue::Nat(expected)) => {
                actual_value >= expected
            }
            _ => false,
        },
    };

    if !matched {
        failed_conditions.push(condition_failure_fragment(rule_id, cond));
    }

    matched
}

fn condition_failure_fragment(rule_id: &str, cond: &PolicyCondition) -> String {
    format!(
        "{rule_id}::{}.{}::{}",
        cond.field_source.as_reason_fragment(),
        cond.field,
        cond.operator.as_reason_fragment()
    )
}

fn resolve_condition_set<'a>(spec: &'a PolicySpec, set_id: &str) -> &'a [String] {
    spec.condition_sets
        .iter()
        .find(|set| set.id == set_id)
        .map(|set| set.values.as_slice())
        .unwrap_or(&[])
}

fn read_field_value(cond: &PolicyCondition, ctx: &PolicyEvalContext<'_>) -> Option<FieldValue> {
    match cond.field_source {
        FieldSource::Tx => read_tx_field(cond.field.as_str(), ctx.tx),
        FieldSource::X402 => read_x402_field(cond.field.as_str(), ctx.x402),
        _ => None,
    }
}

fn read_tx_field(field: &str, tx: &TxContext) -> Option<FieldValue> {
    match field {
        "method" => Some(FieldValue::Text(tx.method.clone())),
        "chain_id" => Some(FieldValue::Nat(tx.chain_id as u128)),
        "to" => tx.to.clone().map(FieldValue::Text),
        "token" => tx.token.clone().map(FieldValue::Text),
        "amount" => tx.amount.map(FieldValue::Nat),
        "selector" => tx.selector.clone().map(FieldValue::Text),
        "gas_limit" => tx.gas_limit.map(|value| FieldValue::Nat(value as u128)),
        "max_fee_per_gas" => tx.max_fee_per_gas.map(FieldValue::Nat),
        "max_priority_fee_per_gas" => tx.max_priority_fee_per_gas.map(FieldValue::Nat),
        "estimated_max_cost" => tx.estimated_max_cost.map(FieldValue::Nat),
        _ => None,
    }
}

fn read_x402_field(field: &str, x402: Option<&X402PaymentContext>) -> Option<FieldValue> {
    let x402 = x402?;
    match field {
        "resource_origin" => Some(FieldValue::Text(x402.resource_origin.clone())),
        "network" => Some(FieldValue::Text(x402.network.clone())),
        "asset" => Some(FieldValue::Text(x402.asset.clone())),
        "pay_to" => Some(FieldValue::Text(x402.pay_to.clone())),
        "amount" => Some(FieldValue::Nat(x402.amount)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        evaluate_policy_specs, ChainType, ConditionOperator, ConditionSet, ConditionValue,
        FieldSource, PolicyAction, PolicyCondition, PolicyDecision, PolicyEvalContext,
        PolicyLifecycleStatus, PolicyRule, PolicySpec,
    };
    use crate::domain::execution::TxContext;
    use crate::domain::request::{X402PaymentContext, X402RetryArtifacts};

    fn tx_context(method: &str, amount: u128) -> TxContext {
        TxContext {
            method: method.to_string(),
            chain_id: 8453,
            to: Some("0x1111111111111111111111111111111111111111".to_string()),
            token: None,
            amount: Some(amount),
            selector: None,
            gas_limit: None,
            max_fee_per_gas: None,
            max_priority_fee_per_gas: None,
            estimated_max_cost: None,
        }
    }

    fn eval_ctx<'a>(tx: &'a TxContext) -> PolicyEvalContext<'a> {
        PolicyEvalContext { tx, x402: None }
    }

    fn x402_eval_ctx<'a>(tx: &'a TxContext, x402: &'a X402PaymentContext) -> PolicyEvalContext<'a> {
        PolicyEvalContext {
            tx,
            x402: Some(x402),
        }
    }

    fn x402_context() -> X402PaymentContext {
        X402PaymentContext {
            resource_origin: "https://api.example.com".to_string(),
            network: "eip155:8453".to_string(),
            asset: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string(),
            pay_to: "0x1111111111111111111111111111111111111111".to_string(),
            amount: 500,
            max_timeout_seconds: 30,
            facilitator_url: "https://facilitator.example".to_string(),
            retry_artifacts: X402RetryArtifacts::default(),
        }
    }

    fn allow_rule(rule_id: &str, require_approval: bool, amount_lte: u128) -> PolicyRule {
        PolicyRule {
            id: rule_id.to_string(),
            method: "eth_sendTransaction".to_string(),
            action: PolicyAction::Allow,
            require_approval,
            conditions: vec![PolicyCondition {
                field_source: FieldSource::Tx,
                field: "amount".to_string(),
                operator: ConditionOperator::Lte,
                value: ConditionValue::Nat(amount_lte),
            }],
        }
    }

    fn deny_rule(rule_id: &str, amount_gte: u128) -> PolicyRule {
        PolicyRule {
            id: rule_id.to_string(),
            method: "eth_sendTransaction".to_string(),
            action: PolicyAction::Deny,
            require_approval: false,
            conditions: vec![PolicyCondition {
                field_source: FieldSource::Tx,
                field: "amount".to_string(),
                operator: ConditionOperator::Gte,
                value: ConditionValue::Nat(amount_gte),
            }],
        }
    }

    #[test]
    fn deny_precedence_wins_over_allow() {
        let policy_allow = PolicySpec {
            rules: vec![allow_rule("allow_low", false, 1_000)],
            condition_sets: vec![],
            aggregations: vec![],
        };
        let policy_deny = PolicySpec {
            rules: vec![deny_rule("deny_large", 500)],
            condition_sets: vec![],
            aggregations: vec![],
        };

        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[
                ("policy-a".to_string(), &policy_allow),
                ("policy-b".to_string(), &policy_deny),
            ],
            &eval_ctx(&tx_context("eth_sendTransaction", 800)),
        );

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(explain.reason_code, "policy_deny::policy-b::deny_large");
        assert_eq!(
            explain.matched_rules,
            vec![
                "policy-a::allow_low".to_string(),
                "policy-b::deny_large".to_string()
            ]
        );
    }

    #[test]
    fn default_deny_when_no_rule_matches() {
        let spec = PolicySpec {
            rules: vec![allow_rule("allow_low", false, 10)],
            condition_sets: vec![],
            aggregations: vec![],
        };

        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[("policy-a".to_string(), &spec)],
            &eval_ctx(&tx_context("eth_sendTransaction", 100)),
        );

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(explain.reason_code, "policy_default_deny");
        assert_eq!(
            explain.failed_conditions,
            vec!["allow_low::tx.amount::lte".to_string()]
        );
    }

    #[test]
    fn escalating_allow_outcomes_escalate() {
        let spec = PolicySpec {
            rules: vec![allow_rule("allow_with_approval", true, 10_000)],
            condition_sets: vec![],
            aggregations: vec![],
        };

        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[("policy-a".to_string(), &spec)],
            &eval_ctx(&tx_context("eth_sendTransaction", 999)),
        );

        assert_eq!(explain.decision, PolicyDecision::Escalate);
        assert_eq!(
            explain.reason_code,
            "policy_escalate::allow_requires_approval"
        );
    }

    #[test]
    fn failed_conditions_are_deterministic() {
        let spec = PolicySpec {
            rules: vec![PolicyRule {
                id: "allow_known_to".to_string(),
                method: "eth_sendTransaction".to_string(),
                action: PolicyAction::Allow,
                require_approval: false,
                conditions: vec![PolicyCondition {
                    field_source: FieldSource::Tx,
                    field: "to".to_string(),
                    operator: ConditionOperator::In,
                    value: ConditionValue::ConditionSetRef("trusted".to_string()),
                }],
            }],
            condition_sets: vec![ConditionSet {
                id: "trusted".to_string(),
                values: vec!["0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()],
            }],
            aggregations: vec![],
        };

        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[("policy-a".to_string(), &spec)],
            &eval_ctx(&tx_context("eth_sendTransaction", 1)),
        );

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(
            explain.failed_conditions,
            vec!["allow_known_to::tx.to::in".to_string()]
        );
        assert_eq!(explain.evaluated_policies, vec!["policy-a".to_string()]);
    }

    #[test]
    fn lifecycle_enum_stays_stable() {
        assert_eq!(
            format!("{:?}", PolicyLifecycleStatus::Active),
            "Active".to_string()
        );
        assert_eq!(format!("{:?}", ChainType::Evm), "Evm".to_string());
    }

    #[test]
    fn x402_text_conditions_support_eq_in_and_not_in() {
        let spec = PolicySpec {
            rules: vec![PolicyRule {
                id: "allow_x402_text".to_string(),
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
                        operator: ConditionOperator::In,
                        value: ConditionValue::TextList(vec![
                            "eip155:1".to_string(),
                            "eip155:8453".to_string(),
                        ]),
                    },
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "asset".to_string(),
                        operator: ConditionOperator::NotIn,
                        value: ConditionValue::TextList(vec![
                            "0x0000000000000000000000000000000000000000".to_string(),
                        ]),
                    },
                    PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "pay_to".to_string(),
                        operator: ConditionOperator::Eq,
                        value: ConditionValue::Text(
                            "0x1111111111111111111111111111111111111111".to_string(),
                        ),
                    },
                ],
            }],
            condition_sets: vec![],
            aggregations: vec![],
        };

        let tx = tx_context("eth_sendTransaction", 1);
        let x402 = x402_context();
        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[("policy-x402".to_string(), &spec)],
            &x402_eval_ctx(&tx, &x402),
        );

        assert_eq!(explain.decision, PolicyDecision::AutoApprove);
        assert_eq!(explain.reason_code, "policy_allow::matched");
        assert!(explain.failed_conditions.is_empty());
    }

    #[test]
    fn x402_amount_conditions_support_lte_and_gte() {
        let spec = PolicySpec {
            rules: vec![
                PolicyRule {
                    id: "allow_x402_amount".to_string(),
                    method: "eth_sendTransaction".to_string(),
                    action: PolicyAction::Allow,
                    require_approval: false,
                    conditions: vec![PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "amount".to_string(),
                        operator: ConditionOperator::Lte,
                        value: ConditionValue::Nat(500),
                    }],
                },
                PolicyRule {
                    id: "deny_x402_amount".to_string(),
                    method: "eth_sendTransaction".to_string(),
                    action: PolicyAction::Deny,
                    require_approval: false,
                    conditions: vec![PolicyCondition {
                        field_source: FieldSource::X402,
                        field: "amount".to_string(),
                        operator: ConditionOperator::Gte,
                        value: ConditionValue::Nat(501),
                    }],
                },
            ],
            condition_sets: vec![],
            aggregations: vec![],
        };

        let tx = tx_context("eth_sendTransaction", 1);
        let x402 = x402_context();
        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[("policy-x402".to_string(), &spec)],
            &x402_eval_ctx(&tx, &x402),
        );

        assert_eq!(explain.decision, PolicyDecision::AutoApprove);
        assert_eq!(explain.reason_code, "policy_allow::matched");
        assert_eq!(
            explain.failed_conditions,
            vec!["deny_x402_amount::x402.amount::gte".to_string()]
        );
    }

    #[test]
    fn x402_condition_without_context_fails_closed() {
        let spec = PolicySpec {
            rules: vec![PolicyRule {
                id: "allow_x402_requires_context".to_string(),
                method: "eth_sendTransaction".to_string(),
                action: PolicyAction::Allow,
                require_approval: false,
                conditions: vec![PolicyCondition {
                    field_source: FieldSource::X402,
                    field: "network".to_string(),
                    operator: ConditionOperator::Eq,
                    value: ConditionValue::Text("eip155:8453".to_string()),
                }],
            }],
            condition_sets: vec![],
            aggregations: vec![],
        };

        let tx = tx_context("eth_sendTransaction", 1);
        let explain = evaluate_policy_specs(
            "eth_sendTransaction",
            &[("policy-x402".to_string(), &spec)],
            &eval_ctx(&tx),
        );

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(explain.reason_code, "policy_default_deny");
        assert_eq!(
            explain.failed_conditions,
            vec!["allow_x402_requires_context::x402.network::eq".to_string()]
        );
    }
}

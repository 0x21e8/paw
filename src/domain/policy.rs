use candid::CandidType;
use serde::{Deserialize, Serialize};

use crate::domain::audit::ReasonCode;
use crate::domain::request::RequestIntent;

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
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct X402PolicyContext {
    pub resource_origin: String,
    pub network: String,
    pub asset: String,
    pub pay_to: String,
    pub amount: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyRuleAction {
    AutoApprove,
    Escalate,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyRule {
    pub id: String,
    pub method: String,
    pub action: PolicyRuleAction,
    pub to_equals: Option<String>,
    pub amount_lte: Option<u128>,
    pub amount_gte: Option<u128>,
}

impl PolicyRule {
    pub fn new(id: impl Into<String>, method: impl Into<String>, action: PolicyRuleAction) -> Self {
        Self {
            id: id.into(),
            method: method.into(),
            action,
            to_equals: None,
            amount_lte: None,
            amount_gte: None,
        }
    }

    pub fn with_to_equals(mut self, to_equals: impl Into<String>) -> Self {
        self.to_equals = Some(to_equals.into());
        self
    }

    pub fn with_amount_lte(mut self, amount_lte: u128) -> Self {
        self.amount_lte = Some(amount_lte);
        self
    }

    pub fn with_amount_gte(mut self, amount_gte: u128) -> Self {
        self.amount_gte = Some(amount_gte);
        self
    }

    fn matches(&self, intent: &RequestIntent, failed_conditions: &mut Vec<String>) -> bool {
        let mut matched = true;

        if let Some(to_equals) = &self.to_equals {
            if !to_equals.eq_ignore_ascii_case(&intent.to) {
                failed_conditions.push(format!("{}::tx.to", self.id));
                matched = false;
            }
        }

        if let Some(amount_lte) = self.amount_lte {
            if intent.amount > amount_lte {
                failed_conditions.push(format!("{}::tx.amount_lte", self.id));
                matched = false;
            }
        }

        if let Some(amount_gte) = self.amount_gte {
            if intent.amount < amount_gte {
                failed_conditions.push(format!("{}::tx.amount_gte", self.id));
                matched = false;
            }
        }

        matched
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub rules: Vec<PolicyRule>,
    pub x402: X402PolicyConfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X402PolicyConfig {
    pub allowed_resource_origins: Vec<String>,
    pub allowed_networks: Vec<String>,
    pub allowed_assets: Vec<String>,
    pub allowed_pay_to: Vec<String>,
    pub max_amount: u128,
    pub pinned_facilitators: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            rules: vec![
                PolicyRule::new(
                    "deny_blocked_recipient",
                    "eth_sendTransaction",
                    PolicyRuleAction::Deny,
                )
                .with_to_equals("0x000000000000000000000000000000000000dEaD"),
                PolicyRule::new(
                    "escalate_high_value_transfer",
                    "eth_sendTransaction",
                    PolicyRuleAction::Escalate,
                )
                .with_amount_gte(1_001),
                PolicyRule::new(
                    "auto_approve_low_value_transfer",
                    "eth_sendTransaction",
                    PolicyRuleAction::AutoApprove,
                )
                .with_amount_lte(1_000),
            ],
            x402: X402PolicyConfig {
                allowed_resource_origins: vec!["https://api.example.com".to_string()],
                allowed_networks: vec!["eip155:8453".to_string(), "eip155:84532".to_string()],
                allowed_assets: vec!["0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48".to_string()],
                allowed_pay_to: vec!["0x1111111111111111111111111111111111111111".to_string()],
                max_amount: 10_000,
                pinned_facilitators: vec!["https://facilitator.example".to_string()],
            },
        }
    }
}

impl Policy {
    pub fn evaluate(&self, intent: &RequestIntent) -> PolicyExplain {
        let mut matched_rules = Vec::new();
        let mut failed_conditions = Vec::new();

        let mut first_deny_rule: Option<String> = None;
        let mut first_escalate_rule: Option<String> = None;
        let mut first_auto_approve_rule: Option<String> = None;

        for rule in self
            .rules
            .iter()
            .filter(|rule| rule.method == intent.method)
        {
            if rule.matches(intent, &mut failed_conditions) {
                matched_rules.push(rule.id.clone());

                match rule.action {
                    PolicyRuleAction::Deny if first_deny_rule.is_none() => {
                        first_deny_rule = Some(rule.id.clone())
                    }
                    PolicyRuleAction::Escalate if first_escalate_rule.is_none() => {
                        first_escalate_rule = Some(rule.id.clone())
                    }
                    PolicyRuleAction::AutoApprove if first_auto_approve_rule.is_none() => {
                        first_auto_approve_rule = Some(rule.id.clone())
                    }
                    _ => {}
                }
            }
        }

        if let Some(rule_id) = first_deny_rule {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules,
                failed_conditions,
                reason_code: ReasonCode::policy_rule_deny(&rule_id),
            };
        }

        if let Some(rule_id) = first_escalate_rule {
            return PolicyExplain {
                decision: PolicyDecision::Escalate,
                matched_rules,
                failed_conditions,
                reason_code: ReasonCode::policy_rule_escalate(&rule_id),
            };
        }

        if let Some(rule_id) = first_auto_approve_rule {
            return PolicyExplain {
                decision: PolicyDecision::AutoApprove,
                matched_rules,
                failed_conditions,
                reason_code: ReasonCode::policy_rule_allow(&rule_id),
            };
        }

        PolicyExplain {
            decision: PolicyDecision::Deny,
            matched_rules,
            failed_conditions,
            reason_code: ReasonCode::POLICY_DEFAULT_DENY.to_string(),
        }
    }

    pub fn evaluate_x402(&self, method: &str, context: &X402PolicyContext) -> PolicyExplain {
        if method != "x402_payment" {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules: vec![],
                failed_conditions: vec!["x402::method_scope".to_string()],
                reason_code: ReasonCode::POLICY_DEFAULT_DENY.to_string(),
            };
        }

        let resource_origin_allowed = self.x402.allowed_resource_origins.iter().any(|origin| {
            context
                .resource_origin
                .to_ascii_lowercase()
                .starts_with(&origin.to_ascii_lowercase())
        });
        if !resource_origin_allowed {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules: vec![],
                failed_conditions: vec!["x402::resource_origin".to_string()],
                reason_code: ReasonCode::X402_POLICY_RESOURCE_ORIGIN_DENY.to_string(),
            };
        }

        if !self
            .x402
            .allowed_networks
            .iter()
            .any(|network| network.eq_ignore_ascii_case(&context.network))
        {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules: vec![],
                failed_conditions: vec!["x402::network".to_string()],
                reason_code: ReasonCode::X402_POLICY_NETWORK_DENY.to_string(),
            };
        }

        if !self
            .x402
            .allowed_assets
            .iter()
            .any(|asset| asset.eq_ignore_ascii_case(&context.asset))
        {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules: vec![],
                failed_conditions: vec!["x402::asset".to_string()],
                reason_code: ReasonCode::X402_POLICY_ASSET_DENY.to_string(),
            };
        }

        if !self
            .x402
            .allowed_pay_to
            .iter()
            .any(|pay_to| pay_to.eq_ignore_ascii_case(&context.pay_to))
        {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules: vec![],
                failed_conditions: vec!["x402::pay_to".to_string()],
                reason_code: ReasonCode::X402_POLICY_PAY_TO_DENY.to_string(),
            };
        }

        if context.amount > self.x402.max_amount {
            return PolicyExplain {
                decision: PolicyDecision::Deny,
                matched_rules: vec![],
                failed_conditions: vec!["x402::amount".to_string()],
                reason_code: ReasonCode::X402_POLICY_AMOUNT_CAP_EXCEEDED.to_string(),
            };
        }

        PolicyExplain {
            decision: PolicyDecision::AutoApprove,
            matched_rules: vec!["x402_allow".to_string()],
            failed_conditions: vec![],
            reason_code: ReasonCode::X402_POLICY_ALLOW.to_string(),
        }
    }

    pub fn pinned_facilitators(&self) -> &[String] {
        &self.x402.pinned_facilitators
    }

    pub fn x402_allowed_networks(&self) -> &[String] {
        &self.x402.allowed_networks
    }
}

#[cfg(test)]
mod tests {
    use super::{Policy, PolicyDecision, PolicyRule, PolicyRuleAction, X402PolicyContext};
    use crate::domain::audit::ReasonCode;
    use crate::domain::request::RequestIntent;

    fn intent(method: &str, to: &str, amount: u128) -> RequestIntent {
        RequestIntent {
            method: method.to_string(),
            to: to.to_string(),
            amount,
        }
    }

    #[test]
    fn matching_deny_overrides_matching_allow() {
        let policy = Policy {
            rules: vec![
                PolicyRule::new(
                    "allow_rule",
                    "eth_sendTransaction",
                    PolicyRuleAction::AutoApprove,
                ),
                PolicyRule::new("deny_rule", "eth_sendTransaction", PolicyRuleAction::Deny),
            ],
            ..Policy::default()
        };

        let explain = policy.evaluate(&intent(
            "eth_sendTransaction",
            "0x1111111111111111111111111111111111111111",
            10,
        ));

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(
            explain.reason_code,
            ReasonCode::policy_rule_deny("deny_rule")
        );
    }

    #[test]
    fn no_matching_rule_returns_default_deny() {
        let policy = Policy {
            rules: vec![PolicyRule::new(
                "allow_high",
                "eth_sendTransaction",
                PolicyRuleAction::AutoApprove,
            )
            .with_amount_gte(100)],
            ..Policy::default()
        };

        let explain = policy.evaluate(&intent(
            "eth_sendTransaction",
            "0x1111111111111111111111111111111111111111",
            50,
        ));

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(explain.reason_code, ReasonCode::POLICY_DEFAULT_DENY);
    }

    #[test]
    fn method_mismatch_ignores_rule() {
        let policy = Policy {
            rules: vec![PolicyRule::new(
                "allow_call",
                "eth_call",
                PolicyRuleAction::AutoApprove,
            )],
            ..Policy::default()
        };

        let explain = policy.evaluate(&intent(
            "eth_sendTransaction",
            "0x1111111111111111111111111111111111111111",
            1,
        ));

        assert_eq!(explain.decision, PolicyDecision::Deny);
        assert_eq!(explain.reason_code, ReasonCode::POLICY_DEFAULT_DENY);
        assert!(explain.matched_rules.is_empty());
    }

    #[test]
    fn explain_payload_returns_deterministic_reason_code() {
        let policy = Policy {
            rules: vec![
                PolicyRule::new(
                    "auto_small",
                    "eth_sendTransaction",
                    PolicyRuleAction::AutoApprove,
                )
                .with_amount_lte(100),
                PolicyRule::new(
                    "escalate_large",
                    "eth_sendTransaction",
                    PolicyRuleAction::Escalate,
                )
                .with_amount_gte(101),
            ],
            ..Policy::default()
        };

        let explain = policy.evaluate(&intent(
            "eth_sendTransaction",
            "0x1111111111111111111111111111111111111111",
            150,
        ));

        assert_eq!(explain.decision, PolicyDecision::Escalate);
        assert_eq!(
            explain.reason_code,
            ReasonCode::policy_rule_escalate("escalate_large")
        );
        assert_eq!(explain.matched_rules, vec!["escalate_large"]);
    }

    fn x402_context(
        resource_origin: &str,
        network: &str,
        asset: &str,
        pay_to: &str,
        amount: u128,
    ) -> X402PolicyContext {
        X402PolicyContext {
            resource_origin: resource_origin.to_string(),
            network: network.to_string(),
            asset: asset.to_string(),
            pay_to: pay_to.to_string(),
            amount,
        }
    }

    #[test]
    fn x402_policy_context_checks_are_fail_closed() {
        let policy = Policy::default();

        let deny_origin = policy.evaluate_x402(
            "x402_payment",
            &x402_context(
                "https://evil.example",
                "eip155:8453",
                "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
                "0x1111111111111111111111111111111111111111",
                100,
            ),
        );
        assert_eq!(deny_origin.decision, PolicyDecision::Deny);
        assert_eq!(
            deny_origin.reason_code,
            ReasonCode::X402_POLICY_RESOURCE_ORIGIN_DENY
        );

        let deny_network = policy.evaluate_x402(
            "x402_payment",
            &x402_context(
                "https://api.example.com",
                "eip155:1",
                "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
                "0x1111111111111111111111111111111111111111",
                100,
            ),
        );
        assert_eq!(deny_network.decision, PolicyDecision::Deny);
        assert_eq!(
            deny_network.reason_code,
            ReasonCode::X402_POLICY_NETWORK_DENY
        );

        let deny_asset = policy.evaluate_x402(
            "x402_payment",
            &x402_context(
                "https://api.example.com",
                "eip155:8453",
                "0x0000000000000000000000000000000000000000",
                "0x1111111111111111111111111111111111111111",
                100,
            ),
        );
        assert_eq!(deny_asset.decision, PolicyDecision::Deny);
        assert_eq!(deny_asset.reason_code, ReasonCode::X402_POLICY_ASSET_DENY);

        let deny_pay_to = policy.evaluate_x402(
            "x402_payment",
            &x402_context(
                "https://api.example.com",
                "eip155:8453",
                "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
                "0x9999999999999999999999999999999999999999",
                100,
            ),
        );
        assert_eq!(deny_pay_to.decision, PolicyDecision::Deny);
        assert_eq!(deny_pay_to.reason_code, ReasonCode::X402_POLICY_PAY_TO_DENY);

        let deny_amount = policy.evaluate_x402(
            "x402_payment",
            &x402_context(
                "https://api.example.com",
                "eip155:8453",
                "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
                "0x1111111111111111111111111111111111111111",
                50_000,
            ),
        );
        assert_eq!(deny_amount.decision, PolicyDecision::Deny);
        assert_eq!(
            deny_amount.reason_code,
            ReasonCode::X402_POLICY_AMOUNT_CAP_EXCEEDED
        );

        let allowed = policy.evaluate_x402(
            "x402_payment",
            &x402_context(
                "https://api.example.com",
                "eip155:8453",
                "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
                "0x1111111111111111111111111111111111111111",
                250,
            ),
        );
        assert_eq!(allowed.decision, PolicyDecision::AutoApprove);
        assert_eq!(allowed.reason_code, ReasonCode::X402_POLICY_ALLOW);
    }

    #[test]
    fn x402_policy_method_scope_default_deny_and_deny_precedence() {
        let policy = Policy::default();
        let context = x402_context(
            "https://evil.example",
            "eip155:8453",
            "0xA0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
            "0x1111111111111111111111111111111111111111",
            100,
        );

        let non_x402 = policy.evaluate_x402("eth_sendTransaction", &context);
        assert_eq!(non_x402.decision, PolicyDecision::Deny);
        assert_eq!(non_x402.reason_code, ReasonCode::POLICY_DEFAULT_DENY);

        let x402 = policy.evaluate_x402("x402_payment", &context);
        assert_eq!(x402.decision, PolicyDecision::Deny);
        assert_eq!(
            x402.reason_code,
            ReasonCode::X402_POLICY_RESOURCE_ORIGIN_DENY
        );
    }
}

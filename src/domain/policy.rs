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
}

#[cfg(test)]
mod tests {
    use super::{Policy, PolicyDecision, PolicyRule, PolicyRuleAction};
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
}

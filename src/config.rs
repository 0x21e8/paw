use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};

use crate::domain::x402::X402Capability;

pub const DEFAULT_ALLOWED_X402_NETWORKS: [&str; 2] = ["eip155:8453", "eip155:84532"];
pub const DEFAULT_ECDSA_KEY_NAME: &str = "key_1";
pub const DEFAULT_TRUSTED_FACILITATOR_URL: &str = "https://facilitator.example";
pub const DEFAULT_MAX_X402_PAYMENT_REQUIRED_HEADER_BYTES: u32 = 16 * 1024;
pub const DEFAULT_MAX_X402_PAYMENT_HEADER_BYTES: u32 = 2 * 1024;
pub const DEFAULT_MAX_X402_PAYMENT_RESPONSE_BYTES: u32 = 16 * 1024;
pub const DEFAULT_MAX_X402_FAILURE_DETAIL_BYTES: u32 = 2 * 1024;
pub const DEFAULT_MAX_X402_NONCE_BYTES: u32 = 512;
pub const DEFAULT_MAX_EXPLANATION_BYTES: u32 = 4 * 1024;
pub const DEFAULT_MAX_DEDUP_KEY_BYTES: u32 = 256;
pub const DEFAULT_MAX_AGENT_LABEL_BYTES: u32 = 256;
pub const DEFAULT_MAX_AGENT_METADATA_BYTES: u32 = 4 * 1024;
pub const DEFAULT_MAX_INVITE_LABEL_OVERRIDE_BYTES: u32 = 256;
pub const DEFAULT_MAX_CALLBACK_FAILURE_REASON_BYTES: u32 = 2 * 1024;
pub const DEFAULT_MAX_CLIENT_PROVIDED_ID_BYTES: u32 = 256;
pub const DEFAULT_MAX_REQUESTS_PER_MINUTE_PER_AGENT: u32 = 120;
pub const DEFAULT_MAX_ACTIVE_REQUESTS_PER_AGENT: u32 = 100;
pub const DEFAULT_MAX_GAS_LIMIT: u64 = 30_000_000;
pub const DEFAULT_MAX_MAX_FEE_PER_GAS: u128 = 5_000_000_000_000;
pub const DEFAULT_MAX_MAX_PRIORITY_FEE_PER_GAS: u128 = 1_000_000_000_000;
pub const DEFAULT_MAX_ESTIMATED_FEE_COST: u128 = 10_000_000_000_000_000_000;
pub const DEFAULT_DEDUP_RETENTION_NS: u64 = 86_400_000_000_000;
pub const DEFAULT_REPLAY_RETENTION_NS: u64 = 604_800_000_000_000;

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FacilitatorCapabilityEntry {
    pub url: String,
    pub capabilities: Vec<X402Capability>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FacilitatorCapabilityEntryInput {
    pub url: String,
    pub capabilities: Vec<X402Capability>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum SigningBackend {
    ManagementCanister,
    ChainKeyTestingCanister { canister_id: Principal },
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub allowed_x402_networks: Vec<String>,
    pub ecdsa_key_name: String,
    pub signing_backend: SigningBackend,
    pub facilitator_capabilities: Vec<FacilitatorCapabilityEntry>,
    pub max_x402_payment_required_header_bytes: u32,
    pub max_x402_payment_header_bytes: u32,
    pub max_x402_payment_response_bytes: u32,
    pub max_x402_failure_detail_bytes: u32,
    pub max_x402_nonce_bytes: u32,
    pub max_explanation_bytes: u32,
    pub max_dedup_key_bytes: u32,
    pub max_agent_label_bytes: u32,
    pub max_agent_metadata_bytes: u32,
    pub max_invite_label_override_bytes: u32,
    pub max_callback_failure_reason_bytes: u32,
    pub max_client_provided_id_bytes: u32,
    pub max_requests_per_minute_per_agent: u32,
    pub max_active_requests_per_agent: u32,
    pub max_gas_limit: u64,
    pub max_max_fee_per_gas: u128,
    pub max_max_priority_fee_per_gas: u128,
    pub max_estimated_fee_cost: u128,
    pub dedup_retention_ns: u64,
    pub replay_retention_ns: u64,
    pub read_apis_public: bool,
    pub require_signup_invite_code: bool,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            allowed_x402_networks: DEFAULT_ALLOWED_X402_NETWORKS
                .iter()
                .map(|network| network.to_string())
                .collect(),
            ecdsa_key_name: DEFAULT_ECDSA_KEY_NAME.to_string(),
            signing_backend: SigningBackend::ManagementCanister,
            facilitator_capabilities: vec![FacilitatorCapabilityEntry {
                url: DEFAULT_TRUSTED_FACILITATOR_URL.to_string(),
                capabilities: DEFAULT_ALLOWED_X402_NETWORKS
                    .iter()
                    .map(|network| X402Capability {
                        scheme: "exact".to_string(),
                        network: network.to_string(),
                    })
                    .collect(),
            }],
            max_x402_payment_required_header_bytes: DEFAULT_MAX_X402_PAYMENT_REQUIRED_HEADER_BYTES,
            max_x402_payment_header_bytes: DEFAULT_MAX_X402_PAYMENT_HEADER_BYTES,
            max_x402_payment_response_bytes: DEFAULT_MAX_X402_PAYMENT_RESPONSE_BYTES,
            max_x402_failure_detail_bytes: DEFAULT_MAX_X402_FAILURE_DETAIL_BYTES,
            max_x402_nonce_bytes: DEFAULT_MAX_X402_NONCE_BYTES,
            max_explanation_bytes: DEFAULT_MAX_EXPLANATION_BYTES,
            max_dedup_key_bytes: DEFAULT_MAX_DEDUP_KEY_BYTES,
            max_agent_label_bytes: DEFAULT_MAX_AGENT_LABEL_BYTES,
            max_agent_metadata_bytes: DEFAULT_MAX_AGENT_METADATA_BYTES,
            max_invite_label_override_bytes: DEFAULT_MAX_INVITE_LABEL_OVERRIDE_BYTES,
            max_callback_failure_reason_bytes: DEFAULT_MAX_CALLBACK_FAILURE_REASON_BYTES,
            max_client_provided_id_bytes: DEFAULT_MAX_CLIENT_PROVIDED_ID_BYTES,
            max_requests_per_minute_per_agent: DEFAULT_MAX_REQUESTS_PER_MINUTE_PER_AGENT,
            max_active_requests_per_agent: DEFAULT_MAX_ACTIVE_REQUESTS_PER_AGENT,
            max_gas_limit: DEFAULT_MAX_GAS_LIMIT,
            max_max_fee_per_gas: DEFAULT_MAX_MAX_FEE_PER_GAS,
            max_max_priority_fee_per_gas: DEFAULT_MAX_MAX_PRIORITY_FEE_PER_GAS,
            max_estimated_fee_cost: DEFAULT_MAX_ESTIMATED_FEE_COST,
            dedup_retention_ns: DEFAULT_DEDUP_RETENTION_NS,
            replay_retention_ns: DEFAULT_REPLAY_RETENTION_NS,
            read_apis_public: true,
            require_signup_invite_code: true,
        }
    }
}

#[derive(CandidType, Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct RuntimeConfigInput {
    pub allowed_x402_networks: Option<Vec<String>>,
    pub ecdsa_key_name: Option<String>,
    pub signing_backend: Option<SigningBackend>,
    pub facilitator_capabilities: Option<Vec<FacilitatorCapabilityEntryInput>>,
    pub max_x402_payment_required_header_bytes: Option<u32>,
    pub max_x402_payment_header_bytes: Option<u32>,
    pub max_x402_payment_response_bytes: Option<u32>,
    pub max_x402_failure_detail_bytes: Option<u32>,
    pub max_x402_nonce_bytes: Option<u32>,
    pub max_explanation_bytes: Option<u32>,
    pub max_dedup_key_bytes: Option<u32>,
    pub max_agent_label_bytes: Option<u32>,
    pub max_agent_metadata_bytes: Option<u32>,
    pub max_invite_label_override_bytes: Option<u32>,
    pub max_callback_failure_reason_bytes: Option<u32>,
    pub max_client_provided_id_bytes: Option<u32>,
    pub max_requests_per_minute_per_agent: Option<u32>,
    pub max_active_requests_per_agent: Option<u32>,
    pub max_gas_limit: Option<u64>,
    pub max_max_fee_per_gas: Option<u128>,
    pub max_max_priority_fee_per_gas: Option<u128>,
    pub max_estimated_fee_cost: Option<u128>,
    pub dedup_retention_ns: Option<u64>,
    pub replay_retention_ns: Option<u64>,
    pub read_apis_public: Option<bool>,
    pub require_signup_invite_code: Option<bool>,
}

impl RuntimeConfig {
    pub fn from_input(input: Option<RuntimeConfigInput>) -> Result<Self, String> {
        let mut config = RuntimeConfig::default();
        let Some(input) = input else {
            return Ok(config);
        };

        if let Some(networks) = input.allowed_x402_networks {
            config.allowed_x402_networks = normalize_list(networks);
        }
        if let Some(name) = input.ecdsa_key_name {
            config.ecdsa_key_name = name.trim().to_string();
        }
        if let Some(backend) = input.signing_backend {
            config.signing_backend = backend;
        }
        if let Some(entries) = input.facilitator_capabilities {
            config.facilitator_capabilities = normalize_facilitator_capabilities(entries);
        }
        if let Some(value) = input.max_x402_payment_required_header_bytes {
            config.max_x402_payment_required_header_bytes = value;
        }
        if let Some(value) = input.max_x402_payment_header_bytes {
            config.max_x402_payment_header_bytes = value;
        }
        if let Some(value) = input.max_x402_payment_response_bytes {
            config.max_x402_payment_response_bytes = value;
        }
        if let Some(value) = input.max_x402_failure_detail_bytes {
            config.max_x402_failure_detail_bytes = value;
        }
        if let Some(value) = input.max_x402_nonce_bytes {
            config.max_x402_nonce_bytes = value;
        }
        if let Some(value) = input.max_explanation_bytes {
            config.max_explanation_bytes = value;
        }
        if let Some(value) = input.max_dedup_key_bytes {
            config.max_dedup_key_bytes = value;
        }
        if let Some(value) = input.max_agent_label_bytes {
            config.max_agent_label_bytes = value;
        }
        if let Some(value) = input.max_agent_metadata_bytes {
            config.max_agent_metadata_bytes = value;
        }
        if let Some(value) = input.max_invite_label_override_bytes {
            config.max_invite_label_override_bytes = value;
        }
        if let Some(value) = input.max_callback_failure_reason_bytes {
            config.max_callback_failure_reason_bytes = value;
        }
        if let Some(value) = input.max_client_provided_id_bytes {
            config.max_client_provided_id_bytes = value;
        }
        if let Some(value) = input.max_requests_per_minute_per_agent {
            config.max_requests_per_minute_per_agent = value;
        }
        if let Some(value) = input.max_active_requests_per_agent {
            config.max_active_requests_per_agent = value;
        }
        if let Some(value) = input.max_gas_limit {
            config.max_gas_limit = value;
        }
        if let Some(value) = input.max_max_fee_per_gas {
            config.max_max_fee_per_gas = value;
        }
        if let Some(value) = input.max_max_priority_fee_per_gas {
            config.max_max_priority_fee_per_gas = value;
        }
        if let Some(value) = input.max_estimated_fee_cost {
            config.max_estimated_fee_cost = value;
        }
        if let Some(value) = input.dedup_retention_ns {
            config.dedup_retention_ns = value;
        }
        if let Some(value) = input.replay_retention_ns {
            config.replay_retention_ns = value;
        }
        if let Some(value) = input.read_apis_public {
            config.read_apis_public = value;
        }
        if let Some(value) = input.require_signup_invite_code {
            config.require_signup_invite_code = value;
        }

        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.allowed_x402_networks.is_empty() {
            return Err("allowed_x402_networks cannot be empty".to_string());
        }

        if self.ecdsa_key_name.is_empty() {
            return Err("ecdsa_key_name cannot be empty".to_string());
        }

        if self.facilitator_capabilities.is_empty() {
            return Err("facilitator_capabilities cannot be empty".to_string());
        }

        for (field, value) in [
            (
                "max_x402_payment_required_header_bytes",
                self.max_x402_payment_required_header_bytes,
            ),
            (
                "max_x402_payment_header_bytes",
                self.max_x402_payment_header_bytes,
            ),
            (
                "max_x402_payment_response_bytes",
                self.max_x402_payment_response_bytes,
            ),
            (
                "max_x402_failure_detail_bytes",
                self.max_x402_failure_detail_bytes,
            ),
            ("max_x402_nonce_bytes", self.max_x402_nonce_bytes),
            ("max_explanation_bytes", self.max_explanation_bytes),
            ("max_dedup_key_bytes", self.max_dedup_key_bytes),
            ("max_agent_label_bytes", self.max_agent_label_bytes),
            ("max_agent_metadata_bytes", self.max_agent_metadata_bytes),
            (
                "max_invite_label_override_bytes",
                self.max_invite_label_override_bytes,
            ),
            (
                "max_callback_failure_reason_bytes",
                self.max_callback_failure_reason_bytes,
            ),
            (
                "max_client_provided_id_bytes",
                self.max_client_provided_id_bytes,
            ),
            (
                "max_requests_per_minute_per_agent",
                self.max_requests_per_minute_per_agent,
            ),
            (
                "max_active_requests_per_agent",
                self.max_active_requests_per_agent,
            ),
        ] {
            if value == 0 {
                return Err(format!("{field} must be greater than zero"));
            }
        }

        for (field, value) in [
            ("max_gas_limit", self.max_gas_limit as u128),
            ("max_max_fee_per_gas", self.max_max_fee_per_gas),
            (
                "max_max_priority_fee_per_gas",
                self.max_max_priority_fee_per_gas,
            ),
            ("max_estimated_fee_cost", self.max_estimated_fee_cost),
        ] {
            if value == 0 {
                return Err(format!("{field} must be greater than zero"));
            }
        }

        if self.max_max_priority_fee_per_gas > self.max_max_fee_per_gas {
            return Err(
                "max_max_priority_fee_per_gas cannot exceed max_max_fee_per_gas".to_string(),
            );
        }

        if self.dedup_retention_ns == 0 {
            return Err("dedup_retention_ns must be greater than zero".to_string());
        }
        if self.replay_retention_ns == 0 {
            return Err("replay_retention_ns must be greater than zero".to_string());
        }

        Ok(())
    }
}

fn normalize_list(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }

        if out.iter().all(|existing| existing != trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn normalize_facilitator_capabilities(
    values: Vec<FacilitatorCapabilityEntryInput>,
) -> Vec<FacilitatorCapabilityEntry> {
    let mut out = Vec::new();
    for entry in values {
        let url = entry.url.trim().trim_end_matches('/').to_string();
        if url.is_empty() {
            continue;
        }

        let mut capabilities = Vec::new();
        for capability in entry.capabilities {
            let scheme = capability.scheme.trim().to_ascii_lowercase();
            let network = capability.network.trim().to_ascii_lowercase();
            if scheme.is_empty() || network.is_empty() {
                continue;
            }

            if capabilities.iter().all(|existing: &X402Capability| {
                existing.scheme != scheme || existing.network != network
            }) {
                capabilities.push(X402Capability { scheme, network });
            }
        }

        if capabilities.is_empty() {
            continue;
        }

        if out
            .iter()
            .all(|existing: &FacilitatorCapabilityEntry| existing.url != url)
        {
            out.push(FacilitatorCapabilityEntry { url, capabilities });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use super::{RuntimeConfig, RuntimeConfigInput, SigningBackend};

    #[test]
    fn default_config_is_valid() {
        RuntimeConfig::default()
            .validate()
            .expect("default config should be valid");
    }

    #[test]
    fn input_overrides_defaults() {
        let config = RuntimeConfig::from_input(Some(RuntimeConfigInput {
            allowed_x402_networks: Some(vec!["eip155:1".to_string()]),
            ecdsa_key_name: Some("test_key_1".to_string()),
            signing_backend: Some(SigningBackend::ChainKeyTestingCanister {
                canister_id: Principal::from_text("rrkah-fqaaa-aaaaa-aaaaq-cai")
                    .expect("valid principal"),
            }),
            dedup_retention_ns: Some(10),
            replay_retention_ns: Some(20),
            read_apis_public: Some(false),
            require_signup_invite_code: Some(false),
            ..RuntimeConfigInput::default()
        }))
        .expect("config override should pass");

        assert_eq!(config.allowed_x402_networks, vec!["eip155:1".to_string()]);
        assert_eq!(config.ecdsa_key_name, "test_key_1");
        assert_eq!(
            config.signing_backend,
            SigningBackend::ChainKeyTestingCanister {
                canister_id: Principal::from_text("rrkah-fqaaa-aaaaa-aaaaq-cai")
                    .expect("valid principal"),
            }
        );
        assert_eq!(config.dedup_retention_ns, 10);
        assert_eq!(config.replay_retention_ns, 20);
        assert!(!config.read_apis_public);
        assert!(!config.require_signup_invite_code);
    }

    #[test]
    fn empty_network_list_is_rejected() {
        let err = RuntimeConfig::from_input(Some(RuntimeConfigInput {
            allowed_x402_networks: Some(vec![]),
            ..RuntimeConfigInput::default()
        }))
        .expect_err("empty network list should fail");

        assert_eq!(err, "allowed_x402_networks cannot be empty");
    }

    #[test]
    fn empty_ecdsa_key_name_is_rejected() {
        let err = RuntimeConfig::from_input(Some(RuntimeConfigInput {
            ecdsa_key_name: Some("   ".to_string()),
            ..RuntimeConfigInput::default()
        }))
        .expect_err("empty key name should fail");

        assert_eq!(err, "ecdsa_key_name cannot be empty");
    }
}

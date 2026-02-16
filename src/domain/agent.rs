use candid::{CandidType, Principal};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentStatus {
    Active,
    Suspended,
    Revoked,
}

impl AgentStatus {
    pub fn as_reason_fragment(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Suspended => "suspended",
            Self::Revoked => "revoked",
        }
    }
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum InviteStatus {
    Pending,
    Claimed,
    Revoked,
    Expired,
}

impl InviteStatus {
    pub fn as_reason_fragment(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Claimed => "claimed",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
        }
    }
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum SignupInviteStatus {
    Pending,
    Claimed,
    Revoked,
    Expired,
}

impl SignupInviteStatus {
    pub fn as_reason_fragment(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Claimed => "claimed",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
        }
    }
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentRecord {
    pub agent_id: String,
    pub principal: Principal,
    pub label: String,
    pub metadata: Option<String>,
    pub status: AgentStatus,
    pub policy_binding: Option<String>,
    pub invited_by: Option<Principal>,
    pub invite_id: Option<String>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentInvite {
    pub invite_id: String,
    pub secret_hash: String,
    pub created_by: Principal,
    pub wallet_id: Option<String>,
    pub expected_principal: Option<Principal>,
    pub label: Option<String>,
    pub metadata: Option<String>,
    pub policy_binding: Option<String>,
    pub status: InviteStatus,
    pub expires_at_ns: u64,
    pub claimed_by: Option<Principal>,
    pub claimed_at_ns: Option<u64>,
    pub revoked_at_ns: Option<u64>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentInviteView {
    pub invite_id: String,
    pub created_by: Principal,
    pub wallet_id: Option<String>,
    pub expected_principal: Option<Principal>,
    pub label: Option<String>,
    pub metadata: Option<String>,
    pub policy_binding: Option<String>,
    pub status: InviteStatus,
    pub expires_at_ns: u64,
    pub claimed_by: Option<Principal>,
    pub claimed_at_ns: Option<u64>,
    pub revoked_at_ns: Option<u64>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HumanUser {
    pub user_id: String,
    pub principal: Principal,
    pub display_name: Option<String>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentWallet {
    pub wallet_id: String,
    pub owner_principal: Principal,
    pub agent_principal: Option<Principal>,
    pub label: String,
    pub metadata: Option<String>,
    pub status: AgentStatus,
    pub evm_address: String,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct UserSignupInvite {
    pub invite_id: String,
    pub code_hash: String,
    pub created_by: Principal,
    pub status: SignupInviteStatus,
    pub expires_at_ns: Option<u64>,
    pub claimed_by: Option<Principal>,
    pub claimed_at_ns: Option<u64>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct UserSignupInviteView {
    pub invite_id: String,
    pub created_by: Principal,
    pub status: SignupInviteStatus,
    pub expires_at_ns: Option<u64>,
    pub claimed_by: Option<Principal>,
    pub claimed_at_ns: Option<u64>,
    pub created_at_ns: u64,
    pub updated_at_ns: u64,
}

impl AgentInvite {
    pub fn to_view(&self) -> AgentInviteView {
        AgentInviteView {
            invite_id: self.invite_id.clone(),
            created_by: self.created_by,
            wallet_id: self.wallet_id.clone(),
            expected_principal: self.expected_principal,
            label: self.label.clone(),
            metadata: self.metadata.clone(),
            policy_binding: self.policy_binding.clone(),
            status: self.status.clone(),
            expires_at_ns: self.expires_at_ns,
            claimed_by: self.claimed_by,
            claimed_at_ns: self.claimed_at_ns,
            revoked_at_ns: self.revoked_at_ns,
            created_at_ns: self.created_at_ns,
            updated_at_ns: self.updated_at_ns,
        }
    }
}

impl UserSignupInvite {
    pub fn to_view(&self) -> UserSignupInviteView {
        UserSignupInviteView {
            invite_id: self.invite_id.clone(),
            created_by: self.created_by,
            status: self.status.clone(),
            expires_at_ns: self.expires_at_ns,
            claimed_by: self.claimed_by,
            claimed_at_ns: self.claimed_at_ns,
            created_at_ns: self.created_at_ns,
            updated_at_ns: self.updated_at_ns,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionError {
    pub reason_code: String,
}

impl AgentRecord {
    pub fn transition_to(
        &mut self,
        target_status: AgentStatus,
        updated_at_ns: u64,
    ) -> Result<(), TransitionError> {
        if !is_valid_agent_transition(&self.status, &target_status) {
            return Err(TransitionError {
                reason_code: invalid_agent_transition_reason(&self.status, &target_status),
            });
        }

        self.status = target_status;
        self.updated_at_ns = updated_at_ns;
        Ok(())
    }
}

impl AgentInvite {
    pub fn transition_to(
        &mut self,
        target_status: InviteStatus,
        updated_at_ns: u64,
    ) -> Result<(), TransitionError> {
        if !is_valid_invite_transition(&self.status, &target_status) {
            return Err(TransitionError {
                reason_code: invalid_invite_transition_reason(&self.status, &target_status),
            });
        }

        self.status = target_status;
        self.updated_at_ns = updated_at_ns;
        Ok(())
    }
}

impl UserSignupInvite {
    pub fn transition_to(
        &mut self,
        target_status: SignupInviteStatus,
        updated_at_ns: u64,
    ) -> Result<(), TransitionError> {
        if !is_valid_signup_invite_transition(&self.status, &target_status) {
            return Err(TransitionError {
                reason_code: invalid_signup_invite_transition_reason(&self.status, &target_status),
            });
        }

        self.status = target_status;
        self.updated_at_ns = updated_at_ns;
        Ok(())
    }
}

pub fn is_valid_agent_transition(from: &AgentStatus, to: &AgentStatus) -> bool {
    matches!(
        (from, to),
        (AgentStatus::Active, AgentStatus::Suspended)
            | (AgentStatus::Suspended, AgentStatus::Active)
            | (AgentStatus::Active, AgentStatus::Revoked)
            | (AgentStatus::Suspended, AgentStatus::Revoked)
    )
}

pub fn is_valid_invite_transition(from: &InviteStatus, to: &InviteStatus) -> bool {
    matches!(
        (from, to),
        (InviteStatus::Pending, InviteStatus::Claimed)
            | (InviteStatus::Pending, InviteStatus::Revoked)
            | (InviteStatus::Pending, InviteStatus::Expired)
    )
}

pub fn invalid_agent_transition_reason(from: &AgentStatus, to: &AgentStatus) -> String {
    format!(
        "invalid_transition::agent_{}_{}",
        from.as_reason_fragment(),
        to.as_reason_fragment()
    )
}

pub fn invalid_invite_transition_reason(from: &InviteStatus, to: &InviteStatus) -> String {
    format!(
        "invalid_transition::invite_{}_{}",
        from.as_reason_fragment(),
        to.as_reason_fragment()
    )
}

pub fn is_valid_signup_invite_transition(
    from: &SignupInviteStatus,
    to: &SignupInviteStatus,
) -> bool {
    matches!(
        (from, to),
        (SignupInviteStatus::Pending, SignupInviteStatus::Claimed)
            | (SignupInviteStatus::Pending, SignupInviteStatus::Revoked)
            | (SignupInviteStatus::Pending, SignupInviteStatus::Expired)
    )
}

pub fn invalid_signup_invite_transition_reason(
    from: &SignupInviteStatus,
    to: &SignupInviteStatus,
) -> String {
    format!(
        "invalid_transition::signup_invite_{}_{}",
        from.as_reason_fragment(),
        to.as_reason_fragment()
    )
}

pub fn hash_invite_secret(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    format!("0x{}", hex_bytes(digest.as_slice()))
}

pub fn verify_invite_secret(expected_hash: &str, candidate_secret: &str) -> bool {
    hash_invite_secret(candidate_secret) == expected_hash
}

pub fn build_invite_secret(random_seed: &[u8], invite_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(random_seed);
    hasher.update(invite_id.as_bytes());
    let digest = hasher.finalize();
    format!("0x{}", hex_bytes(digest.as_slice()))
}

pub fn hash_signup_invite_code(code: &str) -> String {
    hash_invite_secret(code)
}

pub fn verify_signup_invite_code(expected_hash: &str, candidate_code: &str) -> bool {
    verify_invite_secret(expected_hash, candidate_code)
}

pub fn build_signup_invite_code(random_seed: &[u8], invite_id: &str) -> String {
    build_invite_secret(random_seed, invite_id)
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use super::{
        build_invite_secret, hash_invite_secret, invalid_agent_transition_reason,
        invalid_invite_transition_reason, verify_invite_secret, AgentInvite, AgentRecord,
        AgentStatus, InviteStatus,
    };

    #[test]
    fn agent_transition_matrix_is_deterministic() {
        let mut agent = AgentRecord {
            agent_id: "agt-00000000000000000001".to_string(),
            principal: Principal::anonymous(),
            label: "agent".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            policy_binding: None,
            invited_by: None,
            invite_id: None,
            created_at_ns: 1,
            updated_at_ns: 1,
        };

        agent
            .transition_to(AgentStatus::Suspended, 2)
            .expect("active -> suspended should pass");
        agent
            .transition_to(AgentStatus::Active, 3)
            .expect("suspended -> active should pass");
        agent
            .transition_to(AgentStatus::Revoked, 4)
            .expect("active -> revoked should pass");

        let err = agent
            .transition_to(AgentStatus::Active, 5)
            .expect_err("revoked -> active should fail");
        assert_eq!(
            err.reason_code,
            invalid_agent_transition_reason(&AgentStatus::Revoked, &AgentStatus::Active)
        );
    }

    #[test]
    fn invite_transition_matrix_is_deterministic() {
        let mut invite = AgentInvite {
            invite_id: "inv-00000000000000000001".to_string(),
            secret_hash: "0xabc".to_string(),
            created_by: Principal::anonymous(),
            wallet_id: None,
            expected_principal: None,
            label: None,
            metadata: None,
            policy_binding: None,
            status: InviteStatus::Pending,
            expires_at_ns: 10,
            claimed_by: None,
            claimed_at_ns: None,
            revoked_at_ns: None,
            created_at_ns: 1,
            updated_at_ns: 1,
        };

        invite
            .transition_to(InviteStatus::Expired, 2)
            .expect("pending -> expired should pass");

        let err = invite
            .transition_to(InviteStatus::Claimed, 3)
            .expect_err("expired -> claimed should fail");
        assert_eq!(
            err.reason_code,
            invalid_invite_transition_reason(&InviteStatus::Expired, &InviteStatus::Claimed)
        );
    }

    #[test]
    fn invite_secret_hash_and_verify_are_consistent() {
        let secret = build_invite_secret(b"seed", "inv-1");
        let hash = hash_invite_secret(&secret);
        assert!(verify_invite_secret(&hash, &secret));
        assert!(!verify_invite_secret(&hash, "wrong-secret"));
    }
}

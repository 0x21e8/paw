use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;

use candid::{decode_one, encode_one, CandidType, Principal};
use ic_stable_structures::memory_manager::{MemoryId, MemoryManager, VirtualMemory};
use ic_stable_structures::storable::Bound;
use ic_stable_structures::{DefaultMemoryImpl, StableBTreeMap, StableCell, Storable};
use serde::{Deserialize, Serialize};

use crate::api::dto::{ApiError, ApiResult, PaginationInput};
use crate::api::pagination::{resolve_pagination, DEFAULT_PAGE_LIMIT};
use crate::config::RuntimeConfig;
use crate::domain::agent::{
    AgentInvite, AgentRecord, AgentStatus, AgentWallet, HumanUser, InviteStatus,
    SignupInviteStatus, UserSignupInvite,
};
use crate::domain::audit::AuditEvent;
use crate::domain::policy::{
    ChainType, PolicyChangeRequestRecord, PolicyHead, PolicyLifecycleStatus, PolicySpec,
    PolicyVersionRecord, SpendWindowAggregate, WalletPolicyBinding,
};
use crate::domain::request::AgentWalletRequest;
use crate::state::ids::{
    format_agent_id, format_invite_id, format_policy_change_id, format_policy_id,
    format_request_id, format_signup_invite_id, format_user_id, format_wallet_id,
};

type Memory = VirtualMemory<DefaultMemoryImpl>;

const MEMORY_ID_REQUESTS: MemoryId = MemoryId::new(0);
const MEMORY_ID_AUDIT_TRAILS: MemoryId = MemoryId::new(1);
const MEMORY_ID_PENDING_APPROVALS: MemoryId = MemoryId::new(2);
const MEMORY_ID_APPROVERS: MemoryId = MemoryId::new(3);
const MEMORY_ID_REQUEST_COUNTER: MemoryId = MemoryId::new(4);
const MEMORY_ID_DEDUP_INDEX: MemoryId = MemoryId::new(5);
const MEMORY_ID_TX_HASH_INDEX: MemoryId = MemoryId::new(6);
const MEMORY_ID_SPEND_HOLDS: MemoryId = MemoryId::new(7);
const MEMORY_ID_X402_RESULT_INDEX: MemoryId = MemoryId::new(8);
const MEMORY_ID_AGENTS: MemoryId = MemoryId::new(9);
const MEMORY_ID_AGENT_PRINCIPAL_INDEX: MemoryId = MemoryId::new(10);
const MEMORY_ID_AGENT_COUNTER: MemoryId = MemoryId::new(11);
const MEMORY_ID_INVITES: MemoryId = MemoryId::new(12);
const MEMORY_ID_PENDING_INVITES: MemoryId = MemoryId::new(13);
const MEMORY_ID_INVITE_COUNTER: MemoryId = MemoryId::new(14);
const MEMORY_ID_X402_NONCE_INDEX: MemoryId = MemoryId::new(15);
const MEMORY_ID_AGENT_USAGE_WINDOWS: MemoryId = MemoryId::new(16);
const MEMORY_ID_USERS: MemoryId = MemoryId::new(17);
const MEMORY_ID_USER_BY_PRINCIPAL: MemoryId = MemoryId::new(18);
const MEMORY_ID_USER_COUNTER: MemoryId = MemoryId::new(19);
const MEMORY_ID_WALLETS: MemoryId = MemoryId::new(20);
const MEMORY_ID_WALLET_OWNER_INDEX: MemoryId = MemoryId::new(21);
const MEMORY_ID_WALLET_AGENT_PRINCIPAL_INDEX: MemoryId = MemoryId::new(22);
const MEMORY_ID_OWNER_WALLET_INDEX: MemoryId = MemoryId::new(23);
const MEMORY_ID_WALLET_COUNTER: MemoryId = MemoryId::new(24);
const MEMORY_ID_USER_SIGNUP_INVITES: MemoryId = MemoryId::new(25);
const MEMORY_ID_USER_SIGNUP_INVITE_HASH_INDEX: MemoryId = MemoryId::new(26);
const MEMORY_ID_USER_SIGNUP_PENDING_INVITES: MemoryId = MemoryId::new(27);
const MEMORY_ID_USER_SIGNUP_INVITE_COUNTER: MemoryId = MemoryId::new(28);

const MEMORY_ID_POLICY_HEADS_V2: MemoryId = MemoryId::new(30);
const MEMORY_ID_POLICY_VERSIONS_V2: MemoryId = MemoryId::new(31);
const MEMORY_ID_POLICY_CHANGES_V2: MemoryId = MemoryId::new(32);
const MEMORY_ID_AGENT_POLICY_BINDINGS_V2: MemoryId = MemoryId::new(33);
const MEMORY_ID_POLICY_COUNTERS_V2: MemoryId = MemoryId::new(34);
const MEMORY_ID_SPEND_WINDOWS_V2: MemoryId = MemoryId::new(35);
const MEMORY_ID_RUNTIME_CONFIG: MemoryId = MemoryId::new(36);
const MEMORY_ID_SCHEMA_VERSION: MemoryId = MemoryId::new(37);
const MEMORY_ID_WALLET_POLICY_BINDINGS_V3: MemoryId = MemoryId::new(38);

const SCHEMA_VERSION_INITIAL: u32 = 1;
const CURRENT_SCHEMA_VERSION: u32 = 3;

#[derive(CandidType, Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct AuditTrail {
    events: Vec<AuditEvent>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpendHold {
    pub request_id: String,
    pub agent_principal: Principal,
    pub amount: u128,
    pub created_at_ns: u64,
    pub released_at_ns: Option<u64>,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct ReplayIndexEntry {
    request_id: String,
    recorded_at_ns: u64,
}

#[derive(CandidType, Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct AgentUsageWindow {
    window_start_ns: u64,
    request_count: u32,
}

#[derive(CandidType, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct LegacyAgentPolicyBinding {
    agent_id: String,
    policy_ids: Vec<String>,
    updated_at_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadActivePolicyError {
    NotFound(String),
    Inactive(String),
    ChainMismatch(String),
    VersionMissing(String),
}

impl Storable for AgentWalletRequest {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode AgentWalletRequest"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode AgentWalletRequest")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode AgentWalletRequest")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for AuditTrail {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode AuditTrail"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode AuditTrail")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode AuditTrail")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for SpendHold {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode SpendHold"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode SpendHold")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode SpendHold")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for AgentRecord {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode AgentRecord"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode AgentRecord")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode AgentRecord")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for AgentInvite {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode AgentInvite"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode AgentInvite")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode AgentInvite")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for HumanUser {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode HumanUser"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode HumanUser")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode HumanUser")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for AgentWallet {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode AgentWallet"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode AgentWallet")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode AgentWallet")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for UserSignupInvite {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode UserSignupInvite"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode UserSignupInvite")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode UserSignupInvite")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for PolicyHead {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode PolicyHead"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode PolicyHead")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode PolicyHead")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for PolicyChangeRequestRecord {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode PolicyChangeRequestRecord"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode PolicyChangeRequestRecord")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode PolicyChangeRequestRecord")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for PolicyVersionRecord {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode PolicyVersionRecord"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode PolicyVersionRecord")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode PolicyVersionRecord")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for LegacyAgentPolicyBinding {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode LegacyAgentPolicyBinding"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode LegacyAgentPolicyBinding")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode LegacyAgentPolicyBinding")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for WalletPolicyBinding {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode WalletPolicyBinding"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode WalletPolicyBinding")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode WalletPolicyBinding")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for SpendWindowAggregate {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode SpendWindowAggregate"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode SpendWindowAggregate")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode SpendWindowAggregate")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for ReplayIndexEntry {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode ReplayIndexEntry"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode ReplayIndexEntry")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode ReplayIndexEntry")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for AgentUsageWindow {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode AgentUsageWindow"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode AgentUsageWindow")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode AgentUsageWindow")
    }

    const BOUND: Bound = Bound::Unbounded;
}

impl Storable for RuntimeConfig {
    fn to_bytes(&self) -> Cow<'_, [u8]> {
        Cow::Owned(encode_one(self).expect("failed to encode RuntimeConfig"))
    }

    fn into_bytes(self) -> Vec<u8> {
        encode_one(self).expect("failed to encode RuntimeConfig")
    }

    fn from_bytes(bytes: Cow<[u8]>) -> Self {
        decode_one(bytes.as_ref()).expect("failed to decode RuntimeConfig")
    }

    const BOUND: Bound = Bound::Unbounded;
}

thread_local! {
    static MEMORY_MANAGER: RefCell<MemoryManager<DefaultMemoryImpl>> =
        RefCell::new(MemoryManager::init(DefaultMemoryImpl::default()));

    static REQUESTS: RefCell<StableBTreeMap<String, AgentWalletRequest, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_REQUESTS))
    );

    static AUDIT_TRAILS: RefCell<StableBTreeMap<String, AuditTrail, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_AUDIT_TRAILS))
    );

    static PENDING_APPROVALS: RefCell<StableBTreeMap<String, bool, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_PENDING_APPROVALS))
    );

    static APPROVERS: RefCell<StableBTreeMap<Principal, bool, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_APPROVERS))
    );

    static REQUEST_COUNTER: RefCell<StableCell<u64, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_REQUEST_COUNTER), 0)
    );

    static DEDUP_INDEX: RefCell<StableBTreeMap<String, ReplayIndexEntry, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_DEDUP_INDEX))
    );

    static TX_HASH_INDEX: RefCell<StableBTreeMap<String, ReplayIndexEntry, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_TX_HASH_INDEX))
    );

    static SPEND_HOLDS: RefCell<StableBTreeMap<String, SpendHold, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_SPEND_HOLDS))
    );

    static X402_RESULT_INDEX: RefCell<StableBTreeMap<String, ReplayIndexEntry, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_X402_RESULT_INDEX))
    );

    static X402_NONCE_INDEX: RefCell<StableBTreeMap<String, ReplayIndexEntry, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_X402_NONCE_INDEX))
    );

    static AGENT_USAGE_WINDOWS: RefCell<StableBTreeMap<String, AgentUsageWindow, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_AGENT_USAGE_WINDOWS))
    );

    static AGENTS: RefCell<StableBTreeMap<String, AgentRecord, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_AGENTS))
    );

    static AGENT_PRINCIPAL_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_AGENT_PRINCIPAL_INDEX))
    );

    static AGENT_COUNTER: RefCell<StableCell<u64, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_AGENT_COUNTER), 0)
    );

    static INVITES: RefCell<StableBTreeMap<String, AgentInvite, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_INVITES))
    );

    static PENDING_INVITES: RefCell<StableBTreeMap<String, bool, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_PENDING_INVITES))
    );

    static INVITE_COUNTER: RefCell<StableCell<u64, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_INVITE_COUNTER), 0)
    );

    static USERS: RefCell<StableBTreeMap<String, HumanUser, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_USERS))
    );

    static USER_BY_PRINCIPAL: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_USER_BY_PRINCIPAL))
    );

    static USER_COUNTER: RefCell<StableCell<u64, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_USER_COUNTER), 0)
    );

    static WALLETS: RefCell<StableBTreeMap<String, AgentWallet, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_WALLETS))
    );

    static WALLET_OWNER_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_WALLET_OWNER_INDEX))
    );

    static WALLET_AGENT_PRINCIPAL_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_WALLET_AGENT_PRINCIPAL_INDEX))
    );

    static OWNER_WALLET_INDEX: RefCell<StableBTreeMap<String, bool, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_OWNER_WALLET_INDEX))
    );

    static WALLET_COUNTER: RefCell<StableCell<u64, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_WALLET_COUNTER), 0)
    );

    static USER_SIGNUP_INVITES: RefCell<StableBTreeMap<String, UserSignupInvite, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_USER_SIGNUP_INVITES))
    );

    static USER_SIGNUP_INVITE_HASH_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_USER_SIGNUP_INVITE_HASH_INDEX))
    );

    static USER_SIGNUP_PENDING_INVITES: RefCell<StableBTreeMap<String, bool, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_USER_SIGNUP_PENDING_INVITES))
    );

    static USER_SIGNUP_INVITE_COUNTER: RefCell<StableCell<u64, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_USER_SIGNUP_INVITE_COUNTER), 0)
    );

    static POLICY_HEADS_V2: RefCell<StableBTreeMap<String, PolicyHead, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_POLICY_HEADS_V2))
    );

    static POLICY_VERSIONS_V2: RefCell<StableBTreeMap<String, PolicyVersionRecord, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_POLICY_VERSIONS_V2))
    );

    static POLICY_CHANGES_V2: RefCell<StableBTreeMap<String, PolicyChangeRequestRecord, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_POLICY_CHANGES_V2))
    );

    static AGENT_POLICY_BINDINGS_V2: RefCell<StableBTreeMap<String, LegacyAgentPolicyBinding, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_AGENT_POLICY_BINDINGS_V2))
    );

    static WALLET_POLICY_BINDINGS_V3: RefCell<StableBTreeMap<String, WalletPolicyBinding, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_WALLET_POLICY_BINDINGS_V3))
    );

    static POLICY_COUNTERS_V2: RefCell<StableBTreeMap<String, u64, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_POLICY_COUNTERS_V2))
    );

    static SPEND_WINDOWS_V2: RefCell<StableBTreeMap<String, SpendWindowAggregate, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_SPEND_WINDOWS_V2))
    );

    static RUNTIME_CONFIG: RefCell<StableCell<RuntimeConfig, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_RUNTIME_CONFIG), RuntimeConfig::default())
    );

    static SCHEMA_VERSION: RefCell<StableCell<u32, Memory>> = RefCell::new(
        StableCell::init(memory(MEMORY_ID_SCHEMA_VERSION), SCHEMA_VERSION_INITIAL)
    );
}

fn memory(memory_id: MemoryId) -> Memory {
    MEMORY_MANAGER.with(|memory_manager| memory_manager.borrow().get(memory_id))
}

pub fn runtime_config() -> RuntimeConfig {
    RUNTIME_CONFIG.with(|config| config.borrow().get().clone())
}

pub fn set_runtime_config(config: RuntimeConfig) {
    RUNTIME_CONFIG.with(|cell| {
        let _ = cell.borrow_mut().set(config);
    });
}

pub fn current_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

pub fn schema_version() -> u32 {
    SCHEMA_VERSION.with(|cell| *cell.borrow().get())
}

pub fn ensure_schema_version() -> Result<(), String> {
    let mut version = schema_version();
    if version > CURRENT_SCHEMA_VERSION {
        return Err(format!(
            "unsupported schema version {version}; current runtime supports up to {CURRENT_SCHEMA_VERSION}"
        ));
    }

    while version < CURRENT_SCHEMA_VERSION {
        version = migrate_schema(version)?;
        SCHEMA_VERSION.with(|cell| {
            cell.borrow_mut().set(version);
        });
    }

    Ok(())
}

fn migrate_schema(version: u32) -> Result<u32, String> {
    match version {
        1 => {
            migrate_legacy_policy_binding_to_authoritative_map();
            Ok(2)
        }
        2 => {
            migrate_agent_policy_bindings_to_wallet_policy_bindings();
            Ok(3)
        }
        _ => Err(format!(
            "unsupported schema migration from version {version}"
        )),
    }
}

fn migrate_legacy_policy_binding_to_authoritative_map() {
    let agents = list_agent_ids()
        .into_iter()
        .filter_map(|agent_id| get_agent(&agent_id))
        .collect::<Vec<_>>();

    for mut agent in agents {
        let Some(legacy_policy_id) = agent.policy_binding.clone() else {
            continue;
        };

        if get_agent_policy_binding_v2(&agent.agent_id).is_none() {
            set_agent_policy_binding_v2(LegacyAgentPolicyBinding {
                agent_id: agent.agent_id.clone(),
                policy_ids: vec![legacy_policy_id],
                updated_at_ns: agent.updated_at_ns,
            });
        }

        agent.policy_binding = None;
        update_agent(agent);
    }
}

fn migrate_agent_policy_bindings_to_wallet_policy_bindings() {
    let mut merged_by_wallet: BTreeMap<String, (Vec<String>, u64)> = BTreeMap::new();

    for binding in list_agent_policy_bindings_v2() {
        let Some(agent) = get_agent(&binding.agent_id) else {
            continue;
        };
        let Some(wallet) = get_wallet_by_agent_principal(&agent.principal) else {
            continue;
        };

        let entry = merged_by_wallet
            .entry(wallet.wallet_id)
            .or_insert_with(|| (Vec::new(), 0));
        entry.0.extend(binding.policy_ids);
        entry.1 = entry.1.max(binding.updated_at_ns);
    }

    for (wallet_id, (mut policy_ids, updated_at_ns)) in merged_by_wallet {
        if get_wallet_policy_binding(&wallet_id).is_some() {
            continue;
        }
        policy_ids.sort();
        policy_ids.dedup();
        set_wallet_policy_binding(WalletPolicyBinding {
            wallet_id,
            policy_ids,
            updated_at_ns,
        });
    }
}

pub fn set_approvers(approvers: Vec<Principal>) {
    APPROVERS.with(|approver_map| {
        let mut approver_map = approver_map.borrow_mut();
        approver_map.clear_new();

        for approver in approvers {
            approver_map.insert(approver, true);
        }
    });
}

pub fn is_approver(principal: &Principal) -> bool {
    APPROVERS.with(|approver_map| approver_map.borrow().get(principal).is_some())
}

pub fn next_request_id() -> String {
    REQUEST_COUNTER.with(|counter| {
        let mut counter = counter.borrow_mut();
        let next = (*counter.get()).saturating_add(1);
        counter.set(next);
        format_request_id(next)
    })
}

pub fn next_agent_id() -> String {
    AGENT_COUNTER.with(|counter| {
        let mut counter = counter.borrow_mut();
        let next = (*counter.get()).saturating_add(1);
        counter.set(next);
        format_agent_id(next)
    })
}

pub fn next_invite_id() -> String {
    INVITE_COUNTER.with(|counter| {
        let mut counter = counter.borrow_mut();
        let next = (*counter.get()).saturating_add(1);
        counter.set(next);
        format_invite_id(next)
    })
}

pub fn next_user_id() -> String {
    USER_COUNTER.with(|counter| {
        let mut counter = counter.borrow_mut();
        let next = (*counter.get()).saturating_add(1);
        counter.set(next);
        format_user_id(next)
    })
}

pub fn next_wallet_id() -> String {
    WALLET_COUNTER.with(|counter| {
        let mut counter = counter.borrow_mut();
        let next = (*counter.get()).saturating_add(1);
        counter.set(next);
        format_wallet_id(next)
    })
}

pub fn next_signup_invite_id() -> String {
    USER_SIGNUP_INVITE_COUNTER.with(|counter| {
        let mut counter = counter.borrow_mut();
        let next = (*counter.get()).saturating_add(1);
        counter.set(next);
        format_signup_invite_id(next)
    })
}

pub fn next_policy_id() -> String {
    let next = next_policy_counter("policy_id");
    format_policy_id(next)
}

pub fn next_policy_change_id() -> String {
    let next = next_policy_counter("policy_change_id");
    format_policy_change_id(next)
}

pub fn insert_request(request: AgentWalletRequest) {
    REQUESTS.with(|requests| {
        requests.borrow_mut().insert(request.id.clone(), request);
    });
}

pub fn get_request(request_id: &str) -> Option<AgentWalletRequest> {
    REQUESTS.with(|requests| requests.borrow().get(&request_id.to_string()))
}

pub fn update_request(request: AgentWalletRequest) {
    REQUESTS.with(|requests| {
        requests.borrow_mut().insert(request.id.clone(), request);
    });
}

pub fn list_requests_by_wallet(wallet_id: &str) -> Vec<AgentWalletRequest> {
    REQUESTS.with(|requests| {
        requests
            .borrow()
            .iter()
            .filter(|entry| entry.value().wallet_id == wallet_id)
            .map(|entry| entry.value().clone())
            .collect()
    })
}

pub fn append_audit_event(event: AuditEvent) {
    AUDIT_TRAILS.with(|audit_trails| {
        let request_id = event.request_id.clone();
        let mut audit_trails = audit_trails.borrow_mut();
        let mut trail = audit_trails.get(&request_id).unwrap_or_default();

        trail.events.push(event);
        audit_trails.insert(request_id, trail);
    });
}

pub fn get_audit_events(request_id: &str) -> Vec<AuditEvent> {
    AUDIT_TRAILS.with(|audit_trails| {
        audit_trails
            .borrow()
            .get(&request_id.to_string())
            .map(|trail| trail.events)
            .unwrap_or_default()
    })
}

pub fn get_audit_events_paginated(
    request_id: &str,
    pagination: Option<&PaginationInput>,
) -> (Vec<AuditEvent>, u64) {
    let events = get_audit_events(request_id);
    let total = events.len() as u64;
    let (offset, limit) = resolve_pagination(pagination, DEFAULT_PAGE_LIMIT);

    let page = events
        .into_iter()
        .skip(offset)
        .take(limit)
        .collect::<Vec<_>>();

    (page, total)
}

pub fn enforce_wallet_rate_limit(
    wallet_id: &str,
    timestamp_ns: u64,
    max_requests_per_minute: u32,
    max_active_requests: u32,
    include_new_request: bool,
) -> ApiResult<()> {
    let active_requests = active_request_count_for_wallet(wallet_id);
    let projected_active = if include_new_request {
        active_requests.saturating_add(1)
    } else {
        active_requests
    };

    if projected_active > max_active_requests as usize {
        return Err(ApiError::new(
            "agent_usage_limit_exceeded::active_requests",
            "agent has too many active requests",
        ));
    }

    let window_start_ns = timestamp_ns.saturating_sub(timestamp_ns % 60_000_000_000);
    let key = wallet_id.to_string();
    AGENT_USAGE_WINDOWS.with(|usage_windows| {
        let mut usage_windows = usage_windows.borrow_mut();
        let mut usage = usage_windows.get(&key).unwrap_or_default();

        if usage.window_start_ns != window_start_ns {
            usage.window_start_ns = window_start_ns;
            usage.request_count = 0;
        }

        if usage.request_count >= max_requests_per_minute {
            return Err(ApiError::new(
                "agent_usage_limit_exceeded::rate_per_minute",
                "agent exceeded max requests per minute",
            ));
        }

        usage.request_count = usage.request_count.saturating_add(1);
        usage_windows.insert(key, usage);
        Ok(())
    })
}

pub fn insert_pending_approval(request_id: &str) {
    PENDING_APPROVALS.with(|pending_approvals| {
        pending_approvals
            .borrow_mut()
            .insert(request_id.to_string(), true);
    });
}

pub fn remove_pending_approval(request_id: &str) {
    PENDING_APPROVALS.with(|pending_approvals| {
        pending_approvals
            .borrow_mut()
            .remove(&request_id.to_string());
    });
}

pub fn pending_approval_ids() -> Vec<String> {
    PENDING_APPROVALS.with(|pending_approvals| {
        pending_approvals
            .borrow()
            .iter()
            .map(|entry| entry.key().clone())
            .collect()
    })
}

pub fn find_request_by_dedup_key(
    wallet_id: &str,
    dedup_key: &str,
    timestamp_ns: u64,
) -> Option<String> {
    let retention_ns = runtime_config().dedup_retention_ns;
    DEDUP_INDEX.with(|dedup_index| {
        let mut dedup_index = dedup_index.borrow_mut();
        let key = dedup_index_key(wallet_id, dedup_key);
        let entry = dedup_index.get(&key)?;

        if replay_entry_is_expired(&entry, retention_ns, timestamp_ns) {
            dedup_index.remove(&key);
            return None;
        }

        Some(entry.request_id)
    })
}

pub fn insert_dedup_key(wallet_id: &str, dedup_key: &str, request_id: &str, timestamp_ns: u64) {
    DEDUP_INDEX.with(|dedup_index| {
        dedup_index.borrow_mut().insert(
            dedup_index_key(wallet_id, dedup_key),
            ReplayIndexEntry {
                request_id: request_id.to_string(),
                recorded_at_ns: timestamp_ns,
            },
        );
    });
}

pub fn record_tx_hash(tx_hash: &str, request_id: &str, timestamp_ns: u64) -> Result<(), String> {
    let retention_ns = runtime_config().replay_retention_ns;
    TX_HASH_INDEX.with(|tx_hash_index| {
        let mut tx_hash_index = tx_hash_index.borrow_mut();
        let key = tx_hash.to_string();
        match tx_hash_index.get(&key) {
            Some(existing)
                if !replay_entry_is_expired(&existing, retention_ns, timestamp_ns)
                    && existing.request_id != request_id =>
            {
                Err(existing.request_id)
            }
            Some(existing) if !replay_entry_is_expired(&existing, retention_ns, timestamp_ns) => {
                Ok(())
            }
            _ => {
                tx_hash_index.insert(
                    key,
                    ReplayIndexEntry {
                        request_id: request_id.to_string(),
                        recorded_at_ns: timestamp_ns,
                    },
                );
                Ok(())
            }
        }
    })
}

pub fn reserve_spend_hold(
    request_id: &str,
    agent_principal: Principal,
    amount: u128,
    timestamp_ns: u64,
) -> bool {
    SPEND_HOLDS.with(|spend_holds| {
        let mut spend_holds = spend_holds.borrow_mut();
        match spend_holds.get(&request_id.to_string()) {
            Some(hold) if hold.released_at_ns.is_none() => false,
            _ => {
                spend_holds.insert(
                    request_id.to_string(),
                    SpendHold {
                        request_id: request_id.to_string(),
                        agent_principal,
                        amount,
                        created_at_ns: timestamp_ns,
                        released_at_ns: None,
                    },
                );
                true
            }
        }
    })
}

pub fn release_spend_hold(request_id: &str, timestamp_ns: u64) -> bool {
    SPEND_HOLDS.with(|spend_holds| {
        let mut spend_holds = spend_holds.borrow_mut();
        let key = request_id.to_string();
        let Some(mut hold) = spend_holds.get(&key) else {
            return false;
        };

        if hold.released_at_ns.is_some() {
            return false;
        }

        hold.released_at_ns = Some(timestamp_ns);
        spend_holds.insert(key, hold);
        true
    })
}

pub fn get_spend_hold(request_id: &str) -> Option<SpendHold> {
    SPEND_HOLDS.with(|spend_holds| spend_holds.borrow().get(&request_id.to_string()))
}

pub fn record_x402_result_submission(
    wallet_id: &str,
    request_id: &str,
    submission_id: &str,
    timestamp_ns: u64,
) -> Result<(), String> {
    let retention_ns = runtime_config().replay_retention_ns;
    X402_RESULT_INDEX.with(|result_index| {
        let mut result_index = result_index.borrow_mut();
        let submission_key = x402_result_index_key(wallet_id, request_id, submission_id);
        match result_index.get(&submission_key) {
            Some(existing) if !replay_entry_is_expired(&existing, retention_ns, timestamp_ns) => {
                Err(existing.request_id)
            }
            _ => {
                result_index.insert(
                    submission_key,
                    ReplayIndexEntry {
                        request_id: request_id.to_string(),
                        recorded_at_ns: timestamp_ns,
                    },
                );
                Ok(())
            }
        }
    })
}

pub fn has_x402_result_submission(
    wallet_id: &str,
    request_id: &str,
    submission_id: &str,
    timestamp_ns: u64,
) -> bool {
    let retention_ns = runtime_config().replay_retention_ns;
    X402_RESULT_INDEX.with(|result_index| {
        let mut result_index = result_index.borrow_mut();
        let key = x402_result_index_key(wallet_id, request_id, submission_id);
        let Some(entry) = result_index.get(&key) else {
            return false;
        };

        if replay_entry_is_expired(&entry, retention_ns, timestamp_ns) {
            result_index.remove(&key);
            return false;
        }

        true
    })
}

pub fn record_x402_nonce(
    wallet_id: &str,
    nonce: &str,
    request_id: &str,
    timestamp_ns: u64,
) -> Result<(), String> {
    let retention_ns = runtime_config().replay_retention_ns;
    X402_NONCE_INDEX.with(|nonce_index| {
        let mut nonce_index = nonce_index.borrow_mut();
        let nonce_key = x402_nonce_index_key(wallet_id, nonce);
        match nonce_index.get(&nonce_key) {
            Some(existing) if !replay_entry_is_expired(&existing, retention_ns, timestamp_ns) => {
                Err(existing.request_id)
            }
            _ => {
                nonce_index.insert(
                    nonce_key,
                    ReplayIndexEntry {
                        request_id: request_id.to_string(),
                        recorded_at_ns: timestamp_ns,
                    },
                );
                Ok(())
            }
        }
    })
}

pub fn has_x402_nonce(wallet_id: &str, nonce: &str, timestamp_ns: u64) -> bool {
    let retention_ns = runtime_config().replay_retention_ns;
    X402_NONCE_INDEX.with(|nonce_index| {
        let mut nonce_index = nonce_index.borrow_mut();
        let key = x402_nonce_index_key(wallet_id, nonce);
        let Some(entry) = nonce_index.get(&key) else {
            return false;
        };

        if replay_entry_is_expired(&entry, retention_ns, timestamp_ns) {
            nonce_index.remove(&key);
            return false;
        }

        true
    })
}

pub fn insert_policy_head(head: PolicyHead) {
    POLICY_HEADS_V2.with(|heads| {
        heads.borrow_mut().insert(head.policy_id.clone(), head);
    });
}

pub fn update_policy_head(head: PolicyHead) {
    POLICY_HEADS_V2.with(|heads| {
        heads.borrow_mut().insert(head.policy_id.clone(), head);
    });
}

pub fn get_policy_head(policy_id: &str) -> Option<PolicyHead> {
    POLICY_HEADS_V2.with(|heads| heads.borrow().get(&policy_id.to_string()))
}

pub fn list_policy_heads() -> Vec<PolicyHead> {
    POLICY_HEADS_V2.with(|heads| {
        heads
            .borrow()
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    })
}

pub fn policy_version_key(policy_id: &str, version: u64) -> String {
    format!("{policy_id}::v{version:020}")
}

pub fn insert_policy_version(record: PolicyVersionRecord) {
    POLICY_VERSIONS_V2.with(|versions| {
        versions.borrow_mut().insert(
            policy_version_key(&record.policy_id, record.version),
            record,
        );
    });
}

pub fn get_policy_version(policy_id: &str, version: u64) -> Option<PolicyVersionRecord> {
    POLICY_VERSIONS_V2.with(|versions| {
        versions
            .borrow()
            .get(&policy_version_key(policy_id, version))
    })
}

pub fn list_policy_versions(policy_id: &str) -> Vec<PolicyVersionRecord> {
    let prefix = format!("{policy_id}::v");
    POLICY_VERSIONS_V2.with(|versions| {
        versions
            .borrow()
            .iter()
            .filter(|entry| entry.key().starts_with(&prefix))
            .map(|entry| entry.value().clone())
            .collect()
    })
}

pub fn insert_policy_change_request(request: PolicyChangeRequestRecord) {
    POLICY_CHANGES_V2.with(|requests| {
        requests
            .borrow_mut()
            .insert(request.change_id.clone(), request);
    });
}

pub fn update_policy_change_request(request: PolicyChangeRequestRecord) {
    POLICY_CHANGES_V2.with(|requests| {
        requests
            .borrow_mut()
            .insert(request.change_id.clone(), request);
    });
}

pub fn get_policy_change_request(change_id: &str) -> Option<PolicyChangeRequestRecord> {
    POLICY_CHANGES_V2.with(|requests| requests.borrow().get(&change_id.to_string()))
}

pub fn list_policy_change_requests() -> Vec<PolicyChangeRequestRecord> {
    POLICY_CHANGES_V2.with(|requests| {
        requests
            .borrow()
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    })
}

fn set_agent_policy_binding_v2(binding: LegacyAgentPolicyBinding) {
    AGENT_POLICY_BINDINGS_V2.with(|bindings| {
        bindings
            .borrow_mut()
            .insert(binding.agent_id.clone(), binding);
    });
}

fn get_agent_policy_binding_v2(agent_id: &str) -> Option<LegacyAgentPolicyBinding> {
    AGENT_POLICY_BINDINGS_V2.with(|bindings| bindings.borrow().get(&agent_id.to_string()))
}

fn list_agent_policy_bindings_v2() -> Vec<LegacyAgentPolicyBinding> {
    AGENT_POLICY_BINDINGS_V2.with(|bindings| {
        bindings
            .borrow()
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    })
}

pub fn set_wallet_policy_binding(binding: WalletPolicyBinding) {
    WALLET_POLICY_BINDINGS_V3.with(|bindings| {
        bindings
            .borrow_mut()
            .insert(binding.wallet_id.clone(), binding);
    });
}

pub fn get_wallet_policy_binding(wallet_id: &str) -> Option<WalletPolicyBinding> {
    WALLET_POLICY_BINDINGS_V3.with(|bindings| bindings.borrow().get(&wallet_id.to_string()))
}

pub fn list_wallet_policy_bindings() -> Vec<WalletPolicyBinding> {
    WALLET_POLICY_BINDINGS_V3.with(|bindings| {
        bindings
            .borrow()
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    })
}

pub fn load_active_policy_specs(
    policy_ids: &[String],
    expected_chain_type: ChainType,
) -> Result<Vec<(String, PolicySpec)>, LoadActivePolicyError> {
    let mut out = Vec::with_capacity(policy_ids.len());

    for policy_id in policy_ids {
        let Some(head) = get_policy_head(policy_id) else {
            return Err(LoadActivePolicyError::NotFound(policy_id.clone()));
        };

        if head.status != PolicyLifecycleStatus::Active {
            return Err(LoadActivePolicyError::Inactive(policy_id.clone()));
        }

        if head.chain_type != expected_chain_type {
            return Err(LoadActivePolicyError::ChainMismatch(policy_id.clone()));
        }

        let Some(version) = get_policy_version(policy_id, head.active_version) else {
            return Err(LoadActivePolicyError::VersionMissing(policy_id.clone()));
        };

        out.push((policy_id.clone(), version.spec));
    }

    Ok(out)
}

pub fn put_spend_window_aggregate(aggregate: SpendWindowAggregate) {
    SPEND_WINDOWS_V2.with(|windows| {
        windows
            .borrow_mut()
            .insert(aggregate.key.clone(), aggregate);
    });
}

pub fn get_spend_window_aggregate(key: &str) -> Option<SpendWindowAggregate> {
    SPEND_WINDOWS_V2.with(|windows| windows.borrow().get(&key.to_string()))
}

pub fn list_spend_window_aggregates() -> Vec<SpendWindowAggregate> {
    SPEND_WINDOWS_V2.with(|windows| {
        windows
            .borrow()
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    })
}

pub fn insert_agent(agent: AgentRecord) {
    AGENT_PRINCIPAL_INDEX.with(|index| {
        index
            .borrow_mut()
            .insert(agent.principal.to_text(), agent.agent_id.clone());
    });

    AGENTS.with(|agents| {
        agents.borrow_mut().insert(agent.agent_id.clone(), agent);
    });
}

pub fn update_agent(agent: AgentRecord) {
    AGENTS.with(|agents| {
        agents.borrow_mut().insert(agent.agent_id.clone(), agent);
    });
}

pub fn get_agent(agent_id: &str) -> Option<AgentRecord> {
    AGENTS.with(|agents| agents.borrow().get(&agent_id.to_string()))
}

pub fn get_agent_by_principal(principal: &Principal) -> Option<AgentRecord> {
    let agent_id = AGENT_PRINCIPAL_INDEX
        .with(|index| index.borrow().get(&principal.to_text()))
        .map(|id| id.to_string())?;
    get_agent(&agent_id)
}

pub fn list_agent_ids() -> Vec<String> {
    AGENTS.with(|agents| {
        agents
            .borrow()
            .iter()
            .map(|entry| entry.key().clone())
            .collect()
    })
}

pub fn agent_exists_for_principal(principal: &Principal) -> bool {
    AGENT_PRINCIPAL_INDEX.with(|index| index.borrow().get(&principal.to_text()).is_some())
}

pub fn is_agent_active(principal: &Principal) -> bool {
    get_agent_by_principal(principal)
        .map(|agent| agent.status == AgentStatus::Active)
        .unwrap_or(false)
}

pub fn insert_invite(invite: AgentInvite) {
    if invite.status == InviteStatus::Pending {
        PENDING_INVITES.with(|pending| {
            pending.borrow_mut().insert(invite.invite_id.clone(), true);
        });
    }

    INVITES.with(|invites| {
        invites
            .borrow_mut()
            .insert(invite.invite_id.clone(), invite);
    });
}

pub fn update_invite(invite: AgentInvite) {
    if invite.status == InviteStatus::Pending {
        PENDING_INVITES.with(|pending| {
            pending.borrow_mut().insert(invite.invite_id.clone(), true);
        });
    } else {
        PENDING_INVITES.with(|pending| {
            pending.borrow_mut().remove(&invite.invite_id);
        });
    }

    INVITES.with(|invites| {
        invites
            .borrow_mut()
            .insert(invite.invite_id.clone(), invite);
    });
}

pub fn get_invite(invite_id: &str) -> Option<AgentInvite> {
    INVITES.with(|invites| invites.borrow().get(&invite_id.to_string()))
}

pub fn list_pending_invite_ids() -> Vec<String> {
    PENDING_INVITES.with(|pending_invites| {
        pending_invites
            .borrow()
            .iter()
            .map(|entry| entry.key().clone())
            .collect()
    })
}

pub fn list_invite_ids() -> Vec<String> {
    INVITES.with(|invites| {
        invites
            .borrow()
            .iter()
            .map(|entry| entry.key().clone())
            .collect()
    })
}

pub fn insert_user(user: HumanUser) {
    USER_BY_PRINCIPAL.with(|index| {
        index
            .borrow_mut()
            .insert(user.principal.to_text(), user.user_id.clone());
    });
    USERS.with(|users| {
        users.borrow_mut().insert(user.user_id.clone(), user);
    });
}

pub fn get_user(user_id: &str) -> Option<HumanUser> {
    USERS.with(|users| users.borrow().get(&user_id.to_string()))
}

pub fn get_user_by_principal(principal: &Principal) -> Option<HumanUser> {
    let user_id = USER_BY_PRINCIPAL
        .with(|index| index.borrow().get(&principal.to_text()))
        .map(|id| id.to_string())?;
    get_user(&user_id)
}

pub fn user_exists_for_principal(principal: &Principal) -> bool {
    USER_BY_PRINCIPAL.with(|index| index.borrow().get(&principal.to_text()).is_some())
}

pub fn insert_wallet(wallet: AgentWallet) {
    WALLET_OWNER_INDEX.with(|index| {
        index
            .borrow_mut()
            .insert(wallet.wallet_id.clone(), wallet.owner_principal.to_text());
    });
    if let Some(agent_principal) = wallet.agent_principal.as_ref() {
        WALLET_AGENT_PRINCIPAL_INDEX.with(|index| {
            index
                .borrow_mut()
                .insert(agent_principal.to_text(), wallet.wallet_id.clone());
        });
    }
    OWNER_WALLET_INDEX.with(|index| {
        index.borrow_mut().insert(
            owner_wallet_index_key(&wallet.owner_principal, &wallet.wallet_id),
            true,
        );
    });
    WALLETS.with(|wallets| {
        wallets
            .borrow_mut()
            .insert(wallet.wallet_id.clone(), wallet);
    });
}

pub fn update_wallet(wallet: AgentWallet) {
    let previous = get_wallet(&wallet.wallet_id);
    if let Some(previous_wallet) = previous {
        if let Some(previous_agent) = previous_wallet.agent_principal {
            WALLET_AGENT_PRINCIPAL_INDEX.with(|index| {
                index.borrow_mut().remove(&previous_agent.to_text());
            });
        }
    }

    if let Some(agent_principal) = wallet.agent_principal.as_ref() {
        WALLET_AGENT_PRINCIPAL_INDEX.with(|index| {
            index
                .borrow_mut()
                .insert(agent_principal.to_text(), wallet.wallet_id.clone());
        });
    }

    WALLETS.with(|wallets| {
        wallets
            .borrow_mut()
            .insert(wallet.wallet_id.clone(), wallet);
    });
}

pub fn get_wallet(wallet_id: &str) -> Option<AgentWallet> {
    WALLETS.with(|wallets| wallets.borrow().get(&wallet_id.to_string()))
}

pub fn list_wallets_by_owner(owner_principal: &Principal) -> Vec<AgentWallet> {
    let prefix = format!("{}::", owner_principal.to_text());
    let wallet_ids = OWNER_WALLET_INDEX.with(|index| {
        index
            .borrow()
            .iter()
            .filter(|entry| entry.key().starts_with(&prefix))
            .map(|entry| entry.key().trim_start_matches(&prefix).to_string())
            .collect::<Vec<_>>()
    });

    wallet_ids
        .into_iter()
        .filter_map(|wallet_id| get_wallet(&wallet_id))
        .collect()
}

pub fn get_wallet_by_agent_principal(agent_principal: &Principal) -> Option<AgentWallet> {
    let wallet_id = WALLET_AGENT_PRINCIPAL_INDEX
        .with(|index| index.borrow().get(&agent_principal.to_text()))
        .map(|id| id.to_string())?;
    get_wallet(&wallet_id)
}

pub fn get_wallet_owner(wallet_id: &str) -> Option<Principal> {
    let owner_text = WALLET_OWNER_INDEX.with(|index| index.borrow().get(&wallet_id.to_string()))?;
    Principal::from_text(&owner_text).ok()
}

pub fn insert_user_signup_invite(invite: UserSignupInvite) {
    USER_SIGNUP_INVITE_HASH_INDEX.with(|index| {
        index
            .borrow_mut()
            .insert(invite.code_hash.clone(), invite.invite_id.clone());
    });
    if invite.status == SignupInviteStatus::Pending {
        USER_SIGNUP_PENDING_INVITES.with(|pending| {
            pending.borrow_mut().insert(invite.invite_id.clone(), true);
        });
    }
    USER_SIGNUP_INVITES.with(|invites| {
        invites
            .borrow_mut()
            .insert(invite.invite_id.clone(), invite);
    });
}

pub fn update_user_signup_invite(invite: UserSignupInvite) {
    if invite.status == SignupInviteStatus::Pending {
        USER_SIGNUP_PENDING_INVITES.with(|pending| {
            pending.borrow_mut().insert(invite.invite_id.clone(), true);
        });
    } else {
        USER_SIGNUP_PENDING_INVITES.with(|pending| {
            pending.borrow_mut().remove(&invite.invite_id);
        });
    }
    USER_SIGNUP_INVITES.with(|invites| {
        invites
            .borrow_mut()
            .insert(invite.invite_id.clone(), invite);
    });
}

pub fn get_user_signup_invite(invite_id: &str) -> Option<UserSignupInvite> {
    USER_SIGNUP_INVITES.with(|invites| invites.borrow().get(&invite_id.to_string()))
}

pub fn get_user_signup_invite_by_hash(code_hash: &str) -> Option<UserSignupInvite> {
    let invite_id = USER_SIGNUP_INVITE_HASH_INDEX
        .with(|index| index.borrow().get(&code_hash.to_string()))
        .map(|value| value.to_string())?;
    get_user_signup_invite(&invite_id)
}

pub fn list_user_signup_invite_ids() -> Vec<String> {
    USER_SIGNUP_INVITES.with(|invites| {
        invites
            .borrow()
            .iter()
            .map(|entry| entry.key().clone())
            .collect()
    })
}

pub fn list_pending_user_signup_invite_ids() -> Vec<String> {
    USER_SIGNUP_PENDING_INVITES.with(|pending| {
        pending
            .borrow()
            .iter()
            .map(|entry| entry.key().clone())
            .collect()
    })
}

#[cfg(test)]
pub fn set_schema_version_for_tests(version: u32) {
    SCHEMA_VERSION.with(|cell| {
        let _ = cell.borrow_mut().set(version);
    });
}

#[cfg(test)]
pub fn reset_for_tests(approvers: Vec<Principal>) {
    REQUESTS.with(|requests| requests.borrow_mut().clear_new());
    AUDIT_TRAILS.with(|audit_trails| audit_trails.borrow_mut().clear_new());
    PENDING_APPROVALS.with(|pending_approvals| pending_approvals.borrow_mut().clear_new());
    APPROVERS.with(|approver_map| approver_map.borrow_mut().clear_new());
    DEDUP_INDEX.with(|dedup_index| dedup_index.borrow_mut().clear_new());
    TX_HASH_INDEX.with(|tx_hash_index| tx_hash_index.borrow_mut().clear_new());
    SPEND_HOLDS.with(|spend_holds| spend_holds.borrow_mut().clear_new());
    X402_RESULT_INDEX.with(|result_index| result_index.borrow_mut().clear_new());
    X402_NONCE_INDEX.with(|nonce_index| nonce_index.borrow_mut().clear_new());
    AGENT_USAGE_WINDOWS.with(|usage_windows| usage_windows.borrow_mut().clear_new());
    AGENTS.with(|agents| agents.borrow_mut().clear_new());
    AGENT_PRINCIPAL_INDEX.with(|index| index.borrow_mut().clear_new());
    INVITES.with(|invites| invites.borrow_mut().clear_new());
    PENDING_INVITES.with(|pending| pending.borrow_mut().clear_new());
    USERS.with(|users| users.borrow_mut().clear_new());
    USER_BY_PRINCIPAL.with(|index| index.borrow_mut().clear_new());
    WALLETS.with(|wallets| wallets.borrow_mut().clear_new());
    WALLET_OWNER_INDEX.with(|index| index.borrow_mut().clear_new());
    WALLET_AGENT_PRINCIPAL_INDEX.with(|index| index.borrow_mut().clear_new());
    OWNER_WALLET_INDEX.with(|index| index.borrow_mut().clear_new());
    USER_SIGNUP_INVITES.with(|invites| invites.borrow_mut().clear_new());
    USER_SIGNUP_INVITE_HASH_INDEX.with(|index| index.borrow_mut().clear_new());
    USER_SIGNUP_PENDING_INVITES.with(|pending| pending.borrow_mut().clear_new());

    POLICY_HEADS_V2.with(|heads| heads.borrow_mut().clear_new());
    POLICY_VERSIONS_V2.with(|versions| versions.borrow_mut().clear_new());
    POLICY_CHANGES_V2.with(|changes| changes.borrow_mut().clear_new());
    AGENT_POLICY_BINDINGS_V2.with(|bindings| bindings.borrow_mut().clear_new());
    WALLET_POLICY_BINDINGS_V3.with(|bindings| bindings.borrow_mut().clear_new());
    POLICY_COUNTERS_V2.with(|counters| counters.borrow_mut().clear_new());
    SPEND_WINDOWS_V2.with(|windows| windows.borrow_mut().clear_new());

    REQUEST_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });
    AGENT_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });
    INVITE_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });
    USER_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });
    WALLET_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });
    USER_SIGNUP_INVITE_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });
    RUNTIME_CONFIG.with(|config| {
        let _ = config.borrow_mut().set(RuntimeConfig::default());
    });
    SCHEMA_VERSION.with(|version| {
        let _ = version.borrow_mut().set(CURRENT_SCHEMA_VERSION);
    });

    set_approvers(approvers);
}

fn dedup_index_key(wallet_id: &str, dedup_key: &str) -> String {
    format!("{wallet_id}::{dedup_key}")
}

fn owner_wallet_index_key(owner_principal: &Principal, wallet_id: &str) -> String {
    format!("{}::{wallet_id}", owner_principal.to_text())
}

fn active_request_count_for_wallet(wallet_id: &str) -> usize {
    REQUESTS.with(|requests| {
        requests
            .borrow()
            .iter()
            .filter(|entry| {
                let request = entry.value();
                request.wallet_id == wallet_id && !request.status.is_terminal()
            })
            .count()
    })
}

fn replay_entry_is_expired(entry: &ReplayIndexEntry, retention_ns: u64, now_ns: u64) -> bool {
    now_ns.saturating_sub(entry.recorded_at_ns) > retention_ns
}

fn x402_result_index_key(wallet_id: &str, request_id: &str, submission_id: &str) -> String {
    format!("{wallet_id}::{request_id}::{submission_id}")
}

fn x402_nonce_index_key(wallet_id: &str, nonce: &str) -> String {
    format!("{wallet_id}::{nonce}")
}

fn next_policy_counter(counter_key: &str) -> u64 {
    POLICY_COUNTERS_V2.with(|counters| {
        let mut counters = counters.borrow_mut();
        let counter_key = counter_key.to_string();
        let next = counters.get(&counter_key).unwrap_or(0).saturating_add(1);
        counters.insert(counter_key, next);
        next
    })
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::api::dto::PaginationInput;
    use crate::config::{RuntimeConfig, RuntimeConfigInput};
    use crate::domain::agent::{AgentRecord, AgentStatus};
    use crate::domain::audit::{AuditEvent, AuditEventType};
    use crate::domain::policy::{
        ChainType, PolicyChangeStatus, PolicyDecision, PolicyExplain, PolicyHead,
        PolicyLifecycleStatus, PolicySpec, PolicyVersionRecord, WalletPolicyBinding,
    };
    use crate::domain::request::{AgentWalletRequest, EvmIntent, RequestIntent, RequestStatus};

    use super::{
        append_audit_event, current_schema_version, enforce_wallet_rate_limit,
        ensure_schema_version, find_request_by_dedup_key, get_agent, get_audit_events_paginated,
        get_policy_head, get_policy_version, get_wallet_policy_binding, has_x402_nonce,
        has_x402_result_submission, insert_agent, insert_dedup_key, insert_pending_approval,
        insert_policy_change_request, insert_policy_head, insert_policy_version, insert_request,
        insert_wallet, list_pending_invite_ids, list_policy_change_requests, next_agent_id,
        next_invite_id, next_policy_change_id, next_policy_id, next_request_id,
        next_signup_invite_id, next_user_id, next_wallet_id, pending_approval_ids,
        policy_version_key, record_tx_hash, record_x402_nonce, record_x402_result_submission,
        remove_pending_approval, reset_for_tests, schema_version, set_runtime_config,
        set_schema_version_for_tests, set_wallet_policy_binding,
    };

    fn principal(seed: u8) -> Principal {
        Principal::self_authenticating([seed; 32])
    }

    fn empty_spec() -> PolicySpec {
        PolicySpec {
            rules: vec![],
            condition_sets: vec![],
            aggregations: vec![],
        }
    }

    fn active_request(request_id: &str, wallet_id: &str, caller: Principal) -> AgentWalletRequest {
        AgentWalletRequest {
            id: request_id.to_string(),
            wallet_id: wallet_id.to_string(),
            submitted_by: caller,
            agent_principal: caller,
            intent: RequestIntent {
                method: "eth_sendTransaction".to_string(),
                chain_id: 8453,
                evm: EvmIntent::Transfer {
                    token: None,
                    to: "0x1111111111111111111111111111111111111111".to_string(),
                    amount: "10".to_string(),
                },
            },
            explanation: "test".to_string(),
            dedup_key: None,
            status: RequestStatus::Approved,
            policy_decision: PolicyDecision::AutoApprove,
            policy_explain: PolicyExplain {
                decision: PolicyDecision::AutoApprove,
                matched_rules: vec!["allow".to_string()],
                failed_conditions: vec![],
                reason_code: "policy_allow::matched".to_string(),
                evaluated_policies: vec!["pol-1".to_string()],
            },
            signed_payload: None,
            tx_hash: None,
            terminal_block_number: None,
            terminal_reason: None,
            spend_hold_released_at_ns: None,
            x402_payment: None,
            created_at_ns: 1,
            updated_at_ns: 1,
        }
    }

    #[test]
    fn pending_index_is_consistent_for_insert_and_remove() {
        reset_for_tests(vec![principal(1)]);

        insert_pending_approval("req-00000000000000000002");
        insert_pending_approval("req-00000000000000000001");

        assert_eq!(
            pending_approval_ids(),
            vec![
                "req-00000000000000000001".to_string(),
                "req-00000000000000000002".to_string()
            ]
        );

        remove_pending_approval("req-00000000000000000001");
        assert_eq!(
            pending_approval_ids(),
            vec!["req-00000000000000000002".to_string()]
        );
    }

    #[test]
    fn request_ids_are_deterministic_and_ordered() {
        reset_for_tests(vec![]);

        assert_eq!(next_request_id(), "req-00000000000000000001");
        assert_eq!(next_request_id(), "req-00000000000000000002");
    }

    #[test]
    fn agent_invite_and_policy_ids_are_deterministic_and_ordered() {
        reset_for_tests(vec![]);

        assert_eq!(next_agent_id(), "agt-00000000000000000001");
        assert_eq!(next_agent_id(), "agt-00000000000000000002");
        assert_eq!(next_invite_id(), "inv-00000000000000000001");
        assert_eq!(next_invite_id(), "inv-00000000000000000002");
        assert_eq!(next_user_id(), "usr-00000000000000000001");
        assert_eq!(next_user_id(), "usr-00000000000000000002");
        assert_eq!(next_wallet_id(), "wlt-00000000000000000001");
        assert_eq!(next_wallet_id(), "wlt-00000000000000000002");
        assert_eq!(next_signup_invite_id(), "suinv-00000000000000000001");
        assert_eq!(next_signup_invite_id(), "suinv-00000000000000000002");
        assert_eq!(next_policy_id(), "pol-00000000000000000001");
        assert_eq!(next_policy_id(), "pol-00000000000000000002");
        assert_eq!(next_policy_change_id(), "polchg-00000000000000000001");
        assert_eq!(next_policy_change_id(), "polchg-00000000000000000002");
    }

    #[test]
    fn pending_invite_index_starts_empty() {
        reset_for_tests(vec![]);
        assert!(list_pending_invite_ids().is_empty());
    }

    #[test]
    fn dedup_and_replay_indexes_expire_after_retention_window() {
        reset_for_tests(vec![]);
        let config = RuntimeConfig::default();
        let wallet_a = "wlt-00000000000000000001";
        let wallet_b = "wlt-00000000000000000002";
        let req1 = "req-00000000000000000001";
        let req2 = "req-00000000000000000002";

        insert_dedup_key(wallet_a, "dedup-key", req1, 1);
        assert_eq!(
            find_request_by_dedup_key(wallet_a, "dedup-key", 2),
            Some(req1.to_string())
        );
        assert_eq!(find_request_by_dedup_key(wallet_b, "dedup-key", 2), None);
        assert_eq!(
            find_request_by_dedup_key(wallet_a, "dedup-key", config.dedup_retention_ns + 2),
            None
        );

        record_tx_hash("0xhash", req1, 1).expect("first tx hash insert should pass");
        assert!(record_tx_hash("0xhash", req2, 2).is_err());
        assert!(record_tx_hash("0xhash", req2, config.replay_retention_ns + 2).is_ok());

        record_x402_result_submission(wallet_a, req1, "submission", 1)
            .expect("first submission id should pass");
        assert!(has_x402_result_submission(wallet_a, req1, "submission", 2));
        assert!(!has_x402_result_submission(wallet_b, req1, "submission", 2));
        assert!(!has_x402_result_submission(
            wallet_a,
            req1,
            "submission",
            config.replay_retention_ns + 2
        ));
        assert!(record_x402_result_submission(
            wallet_a,
            req2,
            "submission",
            config.replay_retention_ns + 3
        )
        .is_ok());

        record_x402_nonce(wallet_a, "nonce-1", req1, 1).expect("first nonce should pass");
        assert!(has_x402_nonce(wallet_a, "nonce-1", 2));
        assert!(!has_x402_nonce(wallet_b, "nonce-1", 2));
        assert!(!has_x402_nonce(
            wallet_a,
            "nonce-1",
            config.replay_retention_ns + 2
        ));
        assert!(
            record_x402_nonce(wallet_a, "nonce-1", req2, config.replay_retention_ns + 3).is_ok()
        );
    }

    #[test]
    fn policy_head_version_and_changes_persist() {
        reset_for_tests(vec![]);

        let policy_id = next_policy_id();
        let head = PolicyHead {
            policy_id: policy_id.clone(),
            owner_id: principal(7),
            created_by: principal(7),
            created_by_delegated_agent: false,
            chain_type: ChainType::Evm,
            status: PolicyLifecycleStatus::Active,
            active_version: 1,
            created_at_ns: 10,
            updated_at_ns: 10,
        };

        insert_policy_head(head.clone());
        insert_policy_version(PolicyVersionRecord {
            policy_id: policy_id.clone(),
            version: 1,
            spec: empty_spec(),
            created_by: principal(7),
            created_by_delegated_agent: false,
            created_at_ns: 10,
        });

        insert_policy_change_request(crate::domain::policy::PolicyChangeRequestRecord {
            change_id: next_policy_change_id(),
            policy_id: policy_id.clone(),
            base_version: 1,
            proposed_spec: empty_spec(),
            explanation: "test".to_string(),
            proposed_by: principal(7),
            status: PolicyChangeStatus::Pending,
            decided_by: None,
            created_at_ns: 11,
            decided_at_ns: None,
        });

        assert_eq!(get_policy_head(&policy_id), Some(head));
        assert!(get_policy_version(&policy_id, 1).is_some());
        assert_eq!(list_policy_change_requests().len(), 1);
    }

    #[test]
    fn policy_binding_crud_is_deterministic() {
        reset_for_tests(vec![]);

        let binding = WalletPolicyBinding {
            wallet_id: "wlt-00000000000000000001".to_string(),
            policy_ids: vec![
                "pol-00000000000000000001".to_string(),
                "pol-00000000000000000002".to_string(),
            ],
            updated_at_ns: 1,
        };

        set_wallet_policy_binding(binding.clone());

        assert_eq!(
            get_wallet_policy_binding("wlt-00000000000000000001"),
            Some(binding)
        );
    }

    #[test]
    fn version_key_is_lexicographically_sorted_by_version() {
        let policy_id = "pol-00000000000000000001";
        let v1 = policy_version_key(policy_id, 1);
        let v10 = policy_version_key(policy_id, 10);
        let v2 = policy_version_key(policy_id, 2);

        let mut keys = vec![v10.clone(), v2.clone(), v1.clone()];
        keys.sort();

        assert_eq!(keys, vec![v1, v2, v10]);
    }

    #[test]
    fn audit_events_pagination_is_deterministic_with_total_count() {
        reset_for_tests(vec![]);
        let request_id = "req-00000000000000000001";
        let actor = principal(9);

        for i in 0..6 {
            append_audit_event(AuditEvent {
                request_id: request_id.to_string(),
                event_type: AuditEventType::StatusTransition,
                from_status: None,
                to_status: None,
                reason_code: format!("event-{i}"),
                actor,
                timestamp_ns: i,
            });
        }

        let (page, total) = get_audit_events_paginated(
            request_id,
            Some(&PaginationInput {
                offset: Some(2),
                limit: Some(3),
            }),
        );
        assert_eq!(total, 6);
        assert_eq!(page.len(), 3);
        assert_eq!(page[0].reason_code, "event-2");
        assert_eq!(page[2].reason_code, "event-4");
    }

    #[test]
    fn schema_migration_moves_legacy_agent_binding_to_authoritative_map() {
        reset_for_tests(vec![]);
        set_schema_version_for_tests(1);

        let agent_id = next_agent_id();
        let wallet_id = next_wallet_id();
        let agent_principal = principal(55);
        let legacy_policy = "pol-00000000000000000077".to_string();
        let agent = AgentRecord {
            agent_id: agent_id.clone(),
            principal: agent_principal,
            label: "legacy".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            policy_binding: Some(legacy_policy.clone()),
            invited_by: None,
            invite_id: None,
            created_at_ns: 1,
            updated_at_ns: 2,
        };
        insert_agent(agent);
        insert_wallet(crate::domain::agent::AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: principal(77),
            agent_principal: Some(agent_principal),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 2,
        });

        ensure_schema_version().expect("schema migration should succeed");
        assert_eq!(schema_version(), current_schema_version());

        let migrated_agent = get_agent(&agent_id).expect("agent should persist");
        assert_eq!(migrated_agent.policy_binding, None);

        let binding = get_wallet_policy_binding(&wallet_id).expect("binding should be migrated");
        assert_eq!(binding.policy_ids, vec![legacy_policy]);
        assert_eq!(binding.updated_at_ns, 2);
    }

    #[test]
    fn schema_migration_does_not_override_existing_authoritative_binding() {
        reset_for_tests(vec![]);
        set_schema_version_for_tests(1);

        let agent_id = next_agent_id();
        let wallet_id = next_wallet_id();
        let agent_principal = principal(56);
        insert_agent(AgentRecord {
            agent_id: agent_id.clone(),
            principal: agent_principal,
            label: "legacy".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            policy_binding: Some("pol-legacy".to_string()),
            invited_by: None,
            invite_id: None,
            created_at_ns: 1,
            updated_at_ns: 3,
        });
        insert_wallet(crate::domain::agent::AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: principal(78),
            agent_principal: Some(agent_principal),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 3,
        });
        set_wallet_policy_binding(WalletPolicyBinding {
            wallet_id: wallet_id.clone(),
            policy_ids: vec!["pol-authoritative".to_string()],
            updated_at_ns: 4,
        });

        ensure_schema_version().expect("schema migration should succeed");

        let binding = get_wallet_policy_binding(&wallet_id).expect("binding should exist");
        assert_eq!(binding.policy_ids, vec!["pol-authoritative".to_string()]);
        assert_eq!(binding.updated_at_ns, 4);

        let agent = get_agent(&agent_id).expect("agent should exist");
        assert_eq!(agent.policy_binding, None);
    }

    #[test]
    fn schema_version_above_current_is_rejected() {
        reset_for_tests(vec![]);
        set_schema_version_for_tests(current_schema_version().saturating_add(1));

        let err = ensure_schema_version().expect_err("future schema version should fail closed");
        assert!(err.contains("unsupported schema version"));
    }

    #[test]
    fn wallet_rate_limit_enforces_window_and_active_ceiling() {
        reset_for_tests(vec![]);
        let wallet_a = "wlt-00000000000000000001";
        let wallet_b = "wlt-00000000000000000002";
        let caller = principal(1);

        set_runtime_config(
            RuntimeConfig::from_input(Some(RuntimeConfigInput {
                max_requests_per_minute_per_agent: Some(1),
                max_active_requests_per_agent: Some(1),
                ..RuntimeConfigInput::default()
            }))
            .expect("runtime config should be valid"),
        );

        enforce_wallet_rate_limit(wallet_a, 1, 1, 1, false).expect("first action should pass");

        let rate_error = enforce_wallet_rate_limit(wallet_a, 2, 1, 1, false)
            .expect_err("second action in same minute should fail");
        assert_eq!(
            rate_error.reason_code,
            "agent_usage_limit_exceeded::rate_per_minute"
        );

        enforce_wallet_rate_limit(wallet_a, 61_000_000_000, 1, 1, false)
            .expect("window reset should allow action");
        enforce_wallet_rate_limit(wallet_b, 2, 1, 1, false)
            .expect("wallet B should not be throttled by wallet A");

        insert_request(active_request("req-00000000000000000001", wallet_a, caller));
        let active_error = enforce_wallet_rate_limit(wallet_a, 61_000_000_001, 10, 0, true)
            .expect_err("active request ceiling should fail");
        assert_eq!(
            active_error.reason_code,
            "agent_usage_limit_exceeded::active_requests"
        );

        enforce_wallet_rate_limit(wallet_b, 61_000_000_001, 10, 1, true)
            .expect("wallet B active usage should be isolated from wallet A");
    }
}

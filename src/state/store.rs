use std::borrow::Cow;
use std::cell::RefCell;

use candid::{decode_one, encode_one, CandidType, Principal};
use ic_stable_structures::memory_manager::{MemoryId, MemoryManager, VirtualMemory};
use ic_stable_structures::storable::Bound;
use ic_stable_structures::{DefaultMemoryImpl, StableBTreeMap, StableCell, Storable};
use serde::{Deserialize, Serialize};

use crate::domain::audit::AuditEvent;
use crate::domain::policy::Policy;
use crate::domain::request::AgentWalletRequest;
use crate::state::ids::format_request_id;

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

    static DEDUP_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_DEDUP_INDEX))
    );

    static TX_HASH_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_TX_HASH_INDEX))
    );

    static SPEND_HOLDS: RefCell<StableBTreeMap<String, SpendHold, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_SPEND_HOLDS))
    );

    static X402_RESULT_INDEX: RefCell<StableBTreeMap<String, String, Memory>> = RefCell::new(
        StableBTreeMap::init(memory(MEMORY_ID_X402_RESULT_INDEX))
    );
}

fn memory(memory_id: MemoryId) -> Memory {
    MEMORY_MANAGER.with(|memory_manager| memory_manager.borrow().get(memory_id))
}

pub fn current_policy() -> Policy {
    Policy::default()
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

pub fn find_request_by_dedup_key(caller: &Principal, dedup_key: &str) -> Option<String> {
    DEDUP_INDEX.with(|dedup_index| {
        dedup_index
            .borrow()
            .get(&dedup_index_key(caller, dedup_key))
            .map(|request_id| request_id.to_string())
    })
}

pub fn insert_dedup_key(caller: &Principal, dedup_key: &str, request_id: &str) {
    DEDUP_INDEX.with(|dedup_index| {
        dedup_index
            .borrow_mut()
            .insert(dedup_index_key(caller, dedup_key), request_id.to_string());
    });
}

pub fn record_tx_hash(tx_hash: &str, request_id: &str) -> Result<(), String> {
    TX_HASH_INDEX.with(|tx_hash_index| {
        let mut tx_hash_index = tx_hash_index.borrow_mut();
        match tx_hash_index.get(&tx_hash.to_string()) {
            Some(existing_request_id) if existing_request_id != request_id => {
                Err(existing_request_id.to_string())
            }
            Some(_) => Ok(()),
            None => {
                tx_hash_index.insert(tx_hash.to_string(), request_id.to_string());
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

pub fn record_x402_result_submission(submission_id: &str, request_id: &str) -> Result<(), String> {
    X402_RESULT_INDEX.with(|result_index| {
        let mut result_index = result_index.borrow_mut();
        let submission_key = submission_id.to_string();
        match result_index.get(&submission_key) {
            Some(existing_request_id) => Err(existing_request_id.to_string()),
            None => {
                result_index.insert(submission_key, request_id.to_string());
                Ok(())
            }
        }
    })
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

    REQUEST_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });

    set_approvers(approvers);
}

fn dedup_index_key(caller: &Principal, dedup_key: &str) -> String {
    format!("{caller}::{dedup_key}")
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use super::{
        insert_pending_approval, next_request_id, pending_approval_ids, remove_pending_approval,
        reset_for_tests,
    };

    fn principal(seed: u8) -> Principal {
        Principal::self_authenticating([seed; 32])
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
}

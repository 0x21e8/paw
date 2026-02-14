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

#[derive(CandidType, Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct AuditTrail {
    events: Vec<AuditEvent>,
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

#[cfg(test)]
pub fn reset_for_tests(approvers: Vec<Principal>) {
    REQUESTS.with(|requests| requests.borrow_mut().clear_new());
    AUDIT_TRAILS.with(|audit_trails| audit_trails.borrow_mut().clear_new());
    PENDING_APPROVALS.with(|pending_approvals| pending_approvals.borrow_mut().clear_new());
    APPROVERS.with(|approver_map| approver_map.borrow_mut().clear_new());

    REQUEST_COUNTER.with(|counter| {
        counter.borrow_mut().set(0);
    });

    set_approvers(approvers);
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

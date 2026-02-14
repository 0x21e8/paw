use std::collections::{BTreeMap, BTreeSet};

use candid::Principal;

use crate::domain::audit::AuditEvent;
use crate::domain::policy::Policy;
use crate::domain::request::AgentWalletRequest;
use crate::state::ids::RequestIdGenerator;

#[derive(Clone, Debug, Default)]
pub struct AppState {
    requests: BTreeMap<String, AgentWalletRequest>,
    audit_events: BTreeMap<String, Vec<AuditEvent>>,
    pending_approval_ids: BTreeSet<String>,
    approvers: BTreeSet<Principal>,
    pub policy: Policy,
    request_ids: RequestIdGenerator,
}

impl AppState {
    pub fn set_approvers(&mut self, approvers: Vec<Principal>) {
        self.approvers = approvers.into_iter().collect();
    }

    pub fn is_approver(&self, principal: &Principal) -> bool {
        self.approvers.contains(principal)
    }

    pub fn next_request_id(&mut self) -> String {
        self.request_ids.next_id()
    }

    pub fn insert_request(&mut self, request: AgentWalletRequest) {
        self.requests.insert(request.id.clone(), request);
    }

    pub fn get_request(&self, request_id: &str) -> Option<&AgentWalletRequest> {
        self.requests.get(request_id)
    }

    pub fn get_request_mut(&mut self, request_id: &str) -> Option<&mut AgentWalletRequest> {
        self.requests.get_mut(request_id)
    }

    pub fn append_audit_event(&mut self, event: AuditEvent) {
        self.audit_events
            .entry(event.request_id.clone())
            .or_default()
            .push(event);
    }

    pub fn get_audit_events(&self, request_id: &str) -> Vec<AuditEvent> {
        self.audit_events
            .get(request_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn insert_pending_approval(&mut self, request_id: &str) {
        self.pending_approval_ids.insert(request_id.to_string());
    }

    pub fn remove_pending_approval(&mut self, request_id: &str) {
        self.pending_approval_ids.remove(request_id);
    }

    pub fn pending_approval_ids(&self) -> Vec<String> {
        self.pending_approval_ids.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::AppState;

    #[test]
    fn pending_index_is_consistent_for_insert_and_remove() {
        let mut state = AppState::default();
        state.insert_pending_approval("req-00000000000000000002");
        state.insert_pending_approval("req-00000000000000000001");

        assert_eq!(
            state.pending_approval_ids(),
            vec![
                "req-00000000000000000001".to_string(),
                "req-00000000000000000002".to_string()
            ]
        );

        state.remove_pending_approval("req-00000000000000000001");
        assert_eq!(
            state.pending_approval_ids(),
            vec!["req-00000000000000000002".to_string()]
        );
    }
}

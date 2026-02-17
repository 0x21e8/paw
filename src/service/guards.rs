use candid::Principal;

use crate::api::dto::{ApiError, ApiResult};
use crate::domain::agent::{AgentStatus, AgentWallet};
use crate::domain::audit::{AuditEvent, AuditEventType, ReasonCode};
use crate::domain::request::RequestStatus;
use crate::state::store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PolicyCreatorAuth {
    Owner,
    DelegatedAgent,
}

pub(crate) fn ensure_controller(caller: Principal, is_controller: bool) -> ApiResult<()> {
    if is_controller {
        return Ok(());
    }

    Err(ApiError::new(
        ReasonCode::UNAUTHORIZED_CONTROLLER,
        format!("{caller} is not a canister controller"),
    ))
}

pub(crate) fn ensure_policy_owner(caller: Principal, owner_id: Principal) -> ApiResult<()> {
    if caller == owner_id {
        return Ok(());
    }

    Err(ApiError::new(
        "unauthorized_policy_owner",
        "caller is not policy owner",
    ))
}

pub(crate) fn ensure_policy_owner_or_delegated_agent(
    caller: Principal,
    owner_id: Principal,
) -> ApiResult<PolicyCreatorAuth> {
    if caller == Principal::anonymous() {
        return Err(ApiError::new(
            ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED,
            "caller cannot be anonymous",
        ));
    }

    if owner_id == Principal::anonymous() {
        return Err(ApiError::new(
            ReasonCode::ANONYMOUS_PRINCIPAL_NOT_ALLOWED,
            "owner_id cannot be anonymous",
        ));
    }

    if !store::user_exists_for_principal(&owner_id) {
        return Err(ApiError::new(
            ReasonCode::USER_NOT_FOUND,
            format!("policy owner account not found for principal {owner_id}"),
        ));
    }

    if caller == owner_id {
        return Ok(PolicyCreatorAuth::Owner);
    }

    let Some(wallet) = store::get_wallet_by_agent_principal(&caller) else {
        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_POLICY_CREATOR,
            "caller is not an authorized delegated agent for owner",
        ));
    };

    if wallet.owner_principal != owner_id {
        return Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_POLICY_CREATOR,
            "caller is not an authorized delegated agent for owner",
        ));
    }

    if wallet.status != AgentStatus::Active || !store::is_agent_active(&caller) {
        return Err(ApiError::new(
            ReasonCode::AGENT_NOT_ACTIVE,
            "delegated agent or wallet is not active",
        ));
    }

    Ok(PolicyCreatorAuth::DelegatedAgent)
}

pub(crate) fn ensure_active_agent_with_audit(
    agent_principal: Principal,
    actor: Principal,
    request_id: &str,
    status: &RequestStatus,
    timestamp_ns: u64,
) -> ApiResult<()> {
    if store::is_agent_active(&agent_principal) {
        return Ok(());
    }

    store::append_audit_event(AuditEvent {
        request_id: request_id.to_string(),
        event_type: AuditEventType::AuthorizationRejected,
        from_status: Some(status.clone()),
        to_status: Some(status.clone()),
        reason_code: ReasonCode::AGENT_NOT_ACTIVE.to_string(),
        actor,
        timestamp_ns,
    });

    Err(ApiError::new(
        ReasonCode::AGENT_NOT_ACTIVE,
        format!("wallet agent {agent_principal} is not active"),
    ))
}

pub(crate) fn ensure_wallet_owner(caller: Principal, wallet_id: &str) -> ApiResult<AgentWallet> {
    let wallet = store::get_wallet(wallet_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::WALLET_NOT_FOUND,
            format!("wallet {wallet_id} not found"),
        )
    })?;

    if wallet.owner_principal == caller {
        return Ok(wallet);
    }

    Err(ApiError::new(
        ReasonCode::UNAUTHORIZED_WALLET_OWNER,
        "caller is not wallet owner",
    ))
}

pub(crate) fn ensure_wallet_owner_or_active_bound_agent(
    caller: Principal,
    wallet_id: &str,
) -> ApiResult<AgentWallet> {
    let wallet = store::get_wallet(wallet_id).ok_or_else(|| {
        ApiError::new(
            ReasonCode::WALLET_NOT_FOUND,
            format!("wallet {wallet_id} not found"),
        )
    })?;

    if wallet.owner_principal == caller {
        return Ok(wallet);
    }

    if wallet.agent_principal == Some(caller) {
        if wallet.status != AgentStatus::Active || !store::is_agent_active(&caller) {
            return Err(ApiError::new(
                ReasonCode::AGENT_NOT_ACTIVE,
                "wallet-bound agent is not active",
            ));
        }

        return Ok(wallet);
    }

    Err(ApiError::new(
        ReasonCode::UNAUTHORIZED_WALLET_OWNER,
        "caller is not wallet owner",
    ))
}

pub(crate) fn ensure_active_wallet_owner(
    caller: Principal,
    wallet_id: &str,
) -> ApiResult<AgentWallet> {
    let wallet = ensure_wallet_owner(caller, wallet_id)?;
    if wallet.status == AgentStatus::Active {
        return Ok(wallet);
    }

    Err(ApiError::new(
        ReasonCode::AGENT_NOT_ACTIVE,
        format!("wallet {wallet_id} is not active"),
    ))
}

pub(crate) fn ensure_active_wallet_submitter(
    caller: Principal,
    wallet_id: &str,
) -> ApiResult<AgentWallet> {
    let wallet = ensure_active_wallet_owner(caller, wallet_id).or_else(|error| {
        if error.reason_code != ReasonCode::UNAUTHORIZED_WALLET_OWNER {
            return Err(error);
        }

        let wallet = store::get_wallet(wallet_id).ok_or_else(|| {
            ApiError::new(
                ReasonCode::WALLET_NOT_FOUND,
                format!("wallet {wallet_id} not found"),
            )
        })?;

        if wallet.status != AgentStatus::Active {
            return Err(ApiError::new(
                ReasonCode::AGENT_NOT_ACTIVE,
                format!("wallet {wallet_id} is not active"),
            ));
        }

        if wallet.agent_principal == Some(caller) {
            if store::is_agent_active(&caller) {
                return Ok(wallet);
            }

            return Err(ApiError::new(
                ReasonCode::AGENT_NOT_ACTIVE,
                format!("wallet agent {caller} is not active"),
            ));
        }

        Err(ApiError::new(
            ReasonCode::UNAUTHORIZED_WALLET_OWNER,
            "caller is not wallet owner",
        ))
    })?;

    Ok(wallet)
}

pub(crate) fn facilitator_urls_match(left: &str, right: &str) -> bool {
    left.trim_end_matches('/')
        .eq_ignore_ascii_case(right.trim_end_matches('/'))
}

pub(crate) fn validate_field_size(field: &str, value: &str, max_bytes: usize) -> ApiResult<()> {
    if value.len() <= max_bytes {
        return Ok(());
    }

    Err(ApiError::new(
        format!("input_field_too_large::{field}"),
        format!(
            "{field} exceeds max size: {} bytes > {max_bytes} bytes",
            value.len()
        ),
    ))
}

pub(crate) fn validate_x402_field_size(
    field: &str,
    value: &str,
    max_bytes: usize,
) -> ApiResult<()> {
    if value.len() <= max_bytes {
        return Ok(());
    }

    Err(ApiError::new(
        ReasonCode::x402_field_too_large(field),
        format!(
            "{field} exceeds max size: {} bytes > {max_bytes} bytes",
            value.len()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use candid::Principal;

    use crate::domain::agent::{AgentRecord, AgentStatus, AgentWallet, HumanUser};
    use crate::domain::audit::ReasonCode;
    use crate::state::store;

    use super::{
        ensure_active_wallet_owner, ensure_active_wallet_submitter,
        ensure_policy_owner_or_delegated_agent, ensure_wallet_owner,
        ensure_wallet_owner_or_active_bound_agent, validate_field_size, PolicyCreatorAuth,
    };

    fn principal(seed: u8) -> Principal {
        Principal::self_authenticating([seed; 32])
    }

    #[test]
    fn validate_field_size_accepts_exact_byte_boundary() {
        validate_field_size("explanation", "1234", 4).expect("exact boundary should pass");
    }

    #[test]
    fn validate_field_size_rejects_over_limit_with_deterministic_reason() {
        let error = validate_field_size("dedup_key", "12345", 4).expect_err("over-limit must fail");
        assert_eq!(error.reason_code, "input_field_too_large::dedup_key");
    }

    #[test]
    fn validate_field_size_uses_utf8_bytes() {
        let error = validate_field_size("label", "éé", 3).expect_err("utf-8 byte overrun");
        assert_eq!(error.reason_code, "input_field_too_large::label");
        assert!(error.message.contains("4 bytes > 3 bytes"));
    }

    #[test]
    fn ensure_wallet_owner_rejects_non_owner() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let caller = principal(2);
        let wallet_id = "wlt-00000000000000000001".to_string();
        store::insert_wallet(AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: owner,
            agent_principal: Some(principal(3)),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let err =
            ensure_wallet_owner(caller, &wallet_id).expect_err("non-owner caller should fail");
        assert_eq!(err.reason_code, "unauthorized_wallet_owner");
    }

    #[test]
    fn ensure_active_wallet_owner_rejects_non_active_wallet() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let wallet_id = "wlt-00000000000000000001".to_string();
        store::insert_wallet(AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: owner,
            agent_principal: Some(principal(3)),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Suspended,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let err = ensure_active_wallet_owner(owner, &wallet_id)
            .expect_err("suspended wallet should be rejected");
        assert_eq!(err.reason_code, "agent_not_active");
    }

    #[test]
    fn ensure_active_wallet_submitter_allows_linked_active_agent() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let delegated_agent = principal(3);
        let wallet_id = "wlt-00000000000000000001".to_string();
        store::insert_agent(AgentRecord {
            agent_id: "agt-00000000000000000001".to_string(),
            principal: delegated_agent,
            label: "delegated".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            policy_binding: None,
            invited_by: Some(owner),
            invite_id: Some("inv-00000000000000000001".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });
        store::insert_wallet(AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: owner,
            agent_principal: Some(delegated_agent),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let wallet = ensure_active_wallet_submitter(delegated_agent, &wallet_id)
            .expect("linked active agent should be authorized");
        assert_eq!(wallet.wallet_id, wallet_id);
        assert_eq!(wallet.owner_principal, owner);
    }

    #[test]
    fn ensure_active_wallet_submitter_rejects_inactive_agent() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let delegated_agent = principal(3);
        let wallet_id = "wlt-00000000000000000001".to_string();
        store::insert_agent(AgentRecord {
            agent_id: "agt-00000000000000000001".to_string(),
            principal: delegated_agent,
            label: "delegated".to_string(),
            metadata: None,
            status: AgentStatus::Suspended,
            policy_binding: None,
            invited_by: Some(owner),
            invite_id: Some("inv-00000000000000000001".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });
        store::insert_wallet(AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: owner,
            agent_principal: Some(delegated_agent),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let err = ensure_active_wallet_submitter(delegated_agent, &wallet_id)
            .expect_err("inactive linked agent should be rejected");
        assert_eq!(err.reason_code, ReasonCode::AGENT_NOT_ACTIVE);
    }

    #[test]
    fn ensure_wallet_owner_or_active_bound_agent_allows_linked_active_agent() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let delegated_agent = principal(3);
        let wallet_id = "wlt-00000000000000000001".to_string();
        store::insert_agent(AgentRecord {
            agent_id: "agt-00000000000000000001".to_string(),
            principal: delegated_agent,
            label: "delegated".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            policy_binding: None,
            invited_by: Some(owner),
            invite_id: Some("inv-00000000000000000001".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });
        store::insert_wallet(AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: owner,
            agent_principal: Some(delegated_agent),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let wallet = ensure_wallet_owner_or_active_bound_agent(delegated_agent, &wallet_id)
            .expect("linked active agent should be authorized");
        assert_eq!(wallet.wallet_id, wallet_id);
    }

    #[test]
    fn ensure_wallet_owner_or_active_bound_agent_rejects_inactive_linked_agent() {
        store::reset_for_tests(vec![]);
        let owner = principal(1);
        let delegated_agent = principal(3);
        let wallet_id = "wlt-00000000000000000001".to_string();
        store::insert_agent(AgentRecord {
            agent_id: "agt-00000000000000000001".to_string(),
            principal: delegated_agent,
            label: "delegated".to_string(),
            metadata: None,
            status: AgentStatus::Suspended,
            policy_binding: None,
            invited_by: Some(owner),
            invite_id: Some("inv-00000000000000000001".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });
        store::insert_wallet(AgentWallet {
            wallet_id: wallet_id.clone(),
            owner_principal: owner,
            agent_principal: Some(delegated_agent),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let err = ensure_wallet_owner_or_active_bound_agent(delegated_agent, &wallet_id)
            .expect_err("inactive linked agent should be rejected");
        assert_eq!(err.reason_code, ReasonCode::AGENT_NOT_ACTIVE);
    }

    #[test]
    fn ensure_policy_owner_or_delegated_agent_allows_owner() {
        store::reset_for_tests(vec![]);
        let owner = principal(10);
        store::insert_user(HumanUser {
            user_id: "usr-00000000000000000001".to_string(),
            principal: owner,
            display_name: Some("owner".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let auth = ensure_policy_owner_or_delegated_agent(owner, owner)
            .expect("owner should be authorized");
        assert_eq!(auth, PolicyCreatorAuth::Owner);
    }

    #[test]
    fn ensure_policy_owner_or_delegated_agent_allows_linked_active_agent() {
        store::reset_for_tests(vec![]);
        let owner = principal(11);
        let delegated_agent = principal(12);
        store::insert_user(HumanUser {
            user_id: "usr-00000000000000000001".to_string(),
            principal: owner,
            display_name: Some("owner".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });
        store::insert_agent(AgentRecord {
            agent_id: "agt-00000000000000000001".to_string(),
            principal: delegated_agent,
            label: "delegated".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            policy_binding: None,
            invited_by: Some(owner),
            invite_id: Some("inv-00000000000000000001".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });
        store::insert_wallet(AgentWallet {
            wallet_id: "wlt-00000000000000000001".to_string(),
            owner_principal: owner,
            agent_principal: Some(delegated_agent),
            label: "wallet".to_string(),
            metadata: None,
            status: AgentStatus::Active,
            evm_address: "0x0000000000000000000000000000000000000000".to_string(),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let auth = ensure_policy_owner_or_delegated_agent(delegated_agent, owner)
            .expect("delegated agent should be authorized");
        assert_eq!(auth, PolicyCreatorAuth::DelegatedAgent);
    }

    #[test]
    fn ensure_policy_owner_or_delegated_agent_rejects_unlinked_agent() {
        store::reset_for_tests(vec![]);
        let owner = principal(13);
        let attacker = principal(14);
        store::insert_user(HumanUser {
            user_id: "usr-00000000000000000001".to_string(),
            principal: owner,
            display_name: Some("owner".to_string()),
            created_at_ns: 1,
            updated_at_ns: 1,
        });

        let err = ensure_policy_owner_or_delegated_agent(attacker, owner)
            .expect_err("unlinked caller should be rejected");
        assert_eq!(err.reason_code, ReasonCode::UNAUTHORIZED_POLICY_CREATOR);
    }
}

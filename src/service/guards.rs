use candid::Principal;

use crate::api::dto::{ApiError, ApiResult};
use crate::domain::audit::{AuditEvent, AuditEventType, ReasonCode};
use crate::domain::request::RequestStatus;
use crate::state::store;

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

pub(crate) fn ensure_active_agent(caller: Principal) -> ApiResult<()> {
    if store::is_agent_active(&caller) {
        return Ok(());
    }

    Err(ApiError::new(
        ReasonCode::AGENT_NOT_ACTIVE,
        format!("{caller} is not an active registered agent"),
    ))
}

pub(crate) fn ensure_active_agent_with_audit(
    caller: Principal,
    request_id: &str,
    status: &RequestStatus,
    timestamp_ns: u64,
) -> ApiResult<()> {
    if store::is_agent_active(&caller) {
        return Ok(());
    }

    store::append_audit_event(AuditEvent {
        request_id: request_id.to_string(),
        event_type: AuditEventType::AuthorizationRejected,
        from_status: Some(status.clone()),
        to_status: Some(status.clone()),
        reason_code: ReasonCode::AGENT_NOT_ACTIVE.to_string(),
        actor: caller,
        timestamp_ns,
    });

    Err(ApiError::new(
        ReasonCode::AGENT_NOT_ACTIVE,
        "caller is not an active registered agent",
    ))
}

pub(crate) fn facilitator_urls_match(left: &str, right: &str) -> bool {
    left.trim_end_matches('/')
        .eq_ignore_ascii_case(right.trim_end_matches('/'))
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

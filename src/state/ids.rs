pub fn format_request_id(sequence: u64) -> String {
    format!("req-{sequence:020}")
}

pub fn format_agent_id(sequence: u64) -> String {
    format!("agt-{sequence:020}")
}

pub fn format_invite_id(sequence: u64) -> String {
    format!("inv-{sequence:020}")
}

pub fn format_policy_change_id(sequence: u64) -> String {
    format!("polchg-{sequence:020}")
}

pub fn format_policy_id(sequence: u64) -> String {
    format!("pol-{sequence:020}")
}

pub fn format_user_id(sequence: u64) -> String {
    format!("usr-{sequence:020}")
}

pub fn format_wallet_id(sequence: u64) -> String {
    format!("wlt-{sequence:020}")
}

pub fn format_signup_invite_id(sequence: u64) -> String {
    format!("suinv-{sequence:020}")
}

#[cfg(test)]
mod tests {
    use super::{
        format_agent_id, format_invite_id, format_policy_change_id, format_policy_id,
        format_request_id, format_signup_invite_id, format_user_id, format_wallet_id,
    };

    #[test]
    fn request_ids_are_deterministic_and_ordered() {
        assert_eq!(format_request_id(1), "req-00000000000000000001");
        assert_eq!(format_request_id(2), "req-00000000000000000002");
    }

    #[test]
    fn agent_ids_are_deterministic_and_ordered() {
        assert_eq!(format_agent_id(1), "agt-00000000000000000001");
        assert_eq!(format_agent_id(2), "agt-00000000000000000002");
    }

    #[test]
    fn invite_ids_are_deterministic_and_ordered() {
        assert_eq!(format_invite_id(1), "inv-00000000000000000001");
        assert_eq!(format_invite_id(2), "inv-00000000000000000002");
    }

    #[test]
    fn policy_change_ids_are_deterministic_and_ordered() {
        assert_eq!(format_policy_change_id(1), "polchg-00000000000000000001");
        assert_eq!(format_policy_change_id(2), "polchg-00000000000000000002");
    }

    #[test]
    fn policy_ids_are_deterministic_and_ordered() {
        assert_eq!(format_policy_id(1), "pol-00000000000000000001");
        assert_eq!(format_policy_id(2), "pol-00000000000000000002");
    }

    #[test]
    fn user_ids_are_deterministic_and_ordered() {
        assert_eq!(format_user_id(1), "usr-00000000000000000001");
        assert_eq!(format_user_id(2), "usr-00000000000000000002");
    }

    #[test]
    fn wallet_ids_are_deterministic_and_ordered() {
        assert_eq!(format_wallet_id(1), "wlt-00000000000000000001");
        assert_eq!(format_wallet_id(2), "wlt-00000000000000000002");
    }

    #[test]
    fn signup_invite_ids_are_deterministic_and_ordered() {
        assert_eq!(format_signup_invite_id(1), "suinv-00000000000000000001");
        assert_eq!(format_signup_invite_id(2), "suinv-00000000000000000002");
    }
}

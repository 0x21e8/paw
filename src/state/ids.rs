pub fn format_request_id(sequence: u64) -> String {
    format!("req-{sequence:020}")
}

#[cfg(test)]
mod tests {
    use super::format_request_id;

    #[test]
    fn request_ids_are_deterministic_and_ordered() {
        assert_eq!(format_request_id(1), "req-00000000000000000001");
        assert_eq!(format_request_id(2), "req-00000000000000000002");
    }
}

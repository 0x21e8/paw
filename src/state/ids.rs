#[derive(Clone, Debug, Default)]
pub struct RequestIdGenerator {
    next: u64,
}

impl RequestIdGenerator {
    pub fn next_id(&mut self) -> String {
        self.next += 1;
        format!("req-{next:020}", next = self.next)
    }
}

#[cfg(test)]
mod tests {
    use super::RequestIdGenerator;

    #[test]
    fn request_ids_are_deterministic_and_ordered() {
        let mut generator = RequestIdGenerator::default();

        assert_eq!(generator.next_id(), "req-00000000000000000001");
        assert_eq!(generator.next_id(), "req-00000000000000000002");
    }
}

use crate::api::dto::PaginationInput;

pub const DEFAULT_PAGE_LIMIT: u64 = 50;

pub fn resolve_pagination(
    pagination: Option<&PaginationInput>,
    default_limit: u64,
) -> (usize, usize) {
    let offset = pagination
        .and_then(|value| value.offset)
        .unwrap_or_default();
    let limit = pagination
        .and_then(|value| value.limit)
        .unwrap_or(default_limit);

    (to_usize_saturating(offset), to_usize_saturating(limit))
}

fn to_usize_saturating(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use crate::api::dto::PaginationInput;

    use super::{resolve_pagination, DEFAULT_PAGE_LIMIT};

    #[test]
    fn defaults_to_zero_offset_and_default_limit() {
        assert_eq!(resolve_pagination(None, DEFAULT_PAGE_LIMIT), (0, 50));
    }

    #[test]
    fn explicit_limit_zero_is_preserved() {
        let pagination = PaginationInput {
            offset: Some(10),
            limit: Some(0),
        };
        assert_eq!(
            resolve_pagination(Some(&pagination), DEFAULT_PAGE_LIMIT),
            (10, 0)
        );
    }

    #[test]
    fn large_values_saturate_to_usize_bounds() {
        let pagination = PaginationInput {
            offset: Some(u64::MAX),
            limit: Some(u64::MAX),
        };
        assert_eq!(
            resolve_pagination(Some(&pagination), DEFAULT_PAGE_LIMIT),
            (usize::MAX, usize::MAX)
        );
    }
}

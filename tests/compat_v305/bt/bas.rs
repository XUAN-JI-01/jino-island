// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_optional_percentage_after_identifier() {
        let report = [7, 0x21, 0, 0x34, 0x12, 42, 0];
        assert_eq!(service_level(None, parse_status(&report)), Some((42, Some(true))));
        for end in 0..report.len() { assert!(parse_status(&report[..end]).is_none()); }
    }

    #[test]
    fn distinguishes_empty_unknown_and_absent_battery() {
        assert_eq!(service_level(None, parse_status(&[2, 0x41, 0, 0])), Some((0, Some(false))));
        assert_eq!(service_level(Some(75), parse_status(&[2, 1, 0, 255])), Some((75, None)));
        assert_eq!(service_level(Some(0), parse_status(&[0, 0, 0])), None);
        assert_eq!(service_level(Some(18), parse_status(&[2, 0x21])), Some((18, None)));
    }
}

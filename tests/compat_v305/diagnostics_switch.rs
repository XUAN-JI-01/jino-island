// V3.0.5 compatibility fixtures; see LICENSE.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_explicit_switch_starts_collection() {
        assert!(requested(
            ["daozai.exe".to_string(), ARG.to_string()].into_iter()
        ));
        assert!(!requested(
            ["daozai.exe".to_string(), "--settings".to_string()].into_iter()
        ));
    }
}


fn parse(v: &str) -> (u64, u64, u64) {
    let core = v.trim().split(['-', '+']).next().unwrap_or("");
    let mut it = core.split('.').map(|p| p.trim().parse::<u64>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

pub fn version_label(v: &str) -> String {
    let (ma, mi, pa) = parse(v);
    let mut parts = vec![ma];
    if mi != 0 || pa != 0 {
        parts.push(mi);
    }
    if pa != 0 {
        parts.push(pa);
    }
    let body = parts.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".");
    format!("v{body}")
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    parse(candidate) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_examples_from_spec() {
        assert_eq!(version_label("1.0.0"), "v1");
        assert_eq!(version_label("1.1.0"), "v1.1");
        assert_eq!(version_label("1.1.2"), "v1.1.2");
    }

    #[test]
    fn label_keeps_major_and_middle_zero_when_tail_nonzero() {
        assert_eq!(version_label("2.0.0"), "v2");
        assert_eq!(version_label("0.1.0"), "v0.1");
        assert_eq!(version_label("1.0.3"), "v1.0.3");
        assert_eq!(version_label("10.20.30"), "v10.20.30");
    }

    #[test]
    fn label_tolerates_junk_and_prerelease() {
        assert_eq!(version_label("1.2.3-beta.1"), "v1.2.3");
        assert_eq!(version_label(""), "v0");
        assert_eq!(version_label("1"), "v1");
        assert_eq!(version_label("1.5"), "v1.5");
    }

    #[test]
    fn newer_compares_semver() {
        assert!(is_newer("1.1.0", "1.0.0"));
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("2.0.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.1.0"));
        assert!(!is_newer("1.0.0", "2.0.0"));
    }
}

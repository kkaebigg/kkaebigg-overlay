//! 서명 검증·다운로드·설치는 Rust(tauri-plugin-updater)만 맡고 프런트엔 updater 권한을 열지 않는다.

use serde::{Deserialize, Serialize};

pub const LATEST_URL: &str = "https://kkaebigg.com/static/overlay/latest.json";
pub const CHANGELOG_URL: &str = "https://kkaebigg.com/static/overlay/changelog.json";
pub const MAX_LATEST_BYTES: usize = 64 * 1024;
pub const MAX_CHANGELOG_BYTES: usize = 256 * 1024;

#[cfg(not(feature = "updtest"))]
pub fn latest_url() -> String {
    LATEST_URL.to_string()
}

#[cfg(not(feature = "updtest"))]
pub fn changelog_url() -> String {
    CHANGELOG_URL.to_string()
}

#[cfg(feature = "updtest")]
pub fn latest_url() -> String {
    match std::env::var("KKAEBIGG_UPDATE_BASE") {
        Ok(b) if !b.is_empty() => format!("{}/latest.json", b.trim_end_matches('/')),
        _ => LATEST_URL.to_string(),
    }
}

#[cfg(feature = "updtest")]
pub fn changelog_url() -> String {
    match std::env::var("KKAEBIGG_UPDATE_BASE") {
        Ok(b) if !b.is_empty() => format!("{}/changelog.json", b.trim_end_matches('/')),
        _ => CHANGELOG_URL.to_string(),
    }
}

const MAX_ENTRIES: usize = 200;
const MAX_ITEMS: usize = 60;
const MAX_STR: usize = 400;

const EMBEDDED_CHANGELOG: &str = include_str!("../../changelog.json");

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available { version: String, label: String },
    Downloading { percent: u32 },
    Error { message: String },
}

pub fn update_available(s: &UpdateStatus) -> bool {
    matches!(
        s,
        UpdateStatus::Available { .. } | UpdateStatus::Downloading { .. }
    )
}

#[derive(Clone, Debug, Deserialize)]
pub struct Platform {
    pub url: String,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Latest {
    pub version: String,
    #[serde(default)]
    pub platforms: std::collections::HashMap<String, Platform>,
}

/// 정식 빌드는 https://kkaebigg.com 만 허용한다.
pub fn url_allowed(url: &str) -> bool {
    #[cfg(feature = "updtest")]
    if url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost") {
        return true;
    }
    url.starts_with("https://kkaebigg.com/")
}

pub fn parse_latest(raw: &str) -> Result<Latest, String> {
    let l: Latest = serde_json::from_str(raw).map_err(|e| format!("latest.json 파싱 실패: {e}"))?;
    if !valid_version(&l.version) {
        return Err(format!("version 형식 오류: {}", l.version));
    }
    let p = l
        .platforms
        .get("windows-x86_64")
        .ok_or_else(|| "windows-x86_64 플랫폼 없음".to_string())?;
    if !url_allowed(&p.url) {
        return Err("설치 파일 url 은 https://kkaebigg.com 이어야 함".into());
    }
    if p.signature.trim().is_empty() {
        return Err("signature 가 비어 있음".into());
    }
    Ok(l)
}

fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 32
        && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && v.split('.').all(|p| !p.is_empty() && p.len() <= 6)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChangelogEntry {
    pub version: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub items: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Changelog {
    #[serde(default)]
    pub entries: Vec<ChangelogEntry>,
}

pub fn parse_changelog(raw: &str) -> Result<Changelog, String> {
    let c: Changelog =
        serde_json::from_str(raw).map_err(|e| format!("changelog.json 파싱 실패: {e}"))?;
    if c.entries.len() > MAX_ENTRIES {
        return Err("entries 가 너무 많음".into());
    }
    for e in &c.entries {
        if e.version.trim().is_empty() || e.version.len() > MAX_STR {
            return Err("entry version 형식 오류".into());
        }
        if e.date.len() > MAX_STR {
            return Err("entry date 가 너무 김".into());
        }
        if e.items.len() > MAX_ITEMS {
            return Err("entry items 가 너무 많음".into());
        }
        if e.items.iter().any(|s| s.len() > MAX_STR) {
            return Err("item 글자가 너무 김".into());
        }
    }
    Ok(c)
}

pub fn embedded_changelog() -> Changelog {
    parse_changelog(EMBEDDED_CHANGELOG).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_changelog_parses_and_has_first_release() {
        let c = embedded_changelog();
        assert!(!c.entries.is_empty());
        assert!(c.entries.iter().any(|e| e.version.contains('1')));
    }

    #[test]
    fn latest_ok() {
        let raw = r#"{
            "version":"1.1.0","notes":"테스트","pub_date":"2026-12-28T00:00:00Z",
            "platforms":{"windows-x86_64":{"url":"https://kkaebigg.com/x.exe","signature":"abc"}}
        }"#;
        let l = parse_latest(raw).unwrap();
        assert_eq!(l.version, "1.1.0");
    }

    #[test]
    fn latest_rejects_non_https_url() {
        let raw = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"http://kkaebigg.com/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw).is_err());
    }

    #[test]
    fn latest_rejects_other_https_host() {
        let raw = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"https://evil.com/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw).is_err());
        let raw2 = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"https://kkaebigg.com.evil.com/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw2).is_err());
    }

    #[cfg(not(feature = "updtest"))]
    #[test]
    fn latest_rejects_loopback_http_in_release() {
        let raw = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"http://127.0.0.1:8799/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw).is_err());
        let raw2 = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"http://localhost:8799/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw2).is_err());
    }

    #[cfg(feature = "updtest")]
    #[test]
    fn latest_allows_loopback_http_for_tests() {
        let raw = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"http://127.0.0.1:8799/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw).is_ok());
        let raw2 = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"http://localhost:8799/x.exe","signature":"abc"}}}"#;
        assert!(parse_latest(raw2).is_ok());
    }

    #[test]
    fn latest_rejects_missing_platform() {
        let raw = r#"{"version":"1.1.0","platforms":{"linux-x86_64":{"url":"https://kkaebigg.com/x","signature":"abc"}}}"#;
        assert!(parse_latest(raw).is_err());
    }

    #[test]
    fn latest_rejects_empty_signature() {
        let raw = r#"{"version":"1.1.0","platforms":{"windows-x86_64":{"url":"https://kkaebigg.com/x.exe","signature":"  "}}}"#;
        assert!(parse_latest(raw).is_err());
    }

    #[test]
    fn latest_rejects_bad_version() {
        let raw = r#"{"version":"1.1.0-evil; rm","platforms":{"windows-x86_64":{"url":"https://x/x","signature":"a"}}}"#;
        assert!(parse_latest(raw).is_err());
    }

    #[test]
    fn changelog_ok() {
        let raw = r#"{"entries":[{"version":"v1.1","date":"2026.12.28","items":["항목 하나","항목 둘"]}]}"#;
        let c = parse_changelog(raw).unwrap();
        assert_eq!(c.entries.len(), 1);
        assert_eq!(c.entries[0].items.len(), 2);
    }

    #[test]
    fn changelog_rejects_too_many_entries() {
        let mut s = String::from("{\"entries\":[");
        for i in 0..(MAX_ENTRIES + 1) {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"version\":\"v1\"}");
        }
        s.push_str("]}");
        assert!(parse_changelog(&s).is_err());
    }

    #[test]
    fn update_available_flag() {
        assert!(update_available(&UpdateStatus::Available {
            version: "1.1.0".into(),
            label: "v1.1".into()
        }));
        assert!(update_available(&UpdateStatus::Downloading { percent: 10 }));
        assert!(!update_available(&UpdateStatus::UpToDate));
        assert!(!update_available(&UpdateStatus::Idle));
        assert!(!update_available(&UpdateStatus::Error {
            message: "x".into()
        }));
    }
}

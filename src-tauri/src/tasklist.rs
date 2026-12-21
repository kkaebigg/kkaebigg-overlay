
use serde::{Deserialize, Serialize};

use crate::schedule::Reset;

const ALLOWED_PERIODS: [&str; 4] = ["daily", "weekly", "biweekly", "monthly"];
const ALLOWED_ICON_PREFIX: &str = "/assets/";
const ALLOWED_ICON_EXTS: [&str; 4] = [".webp", ".png", ".jpg", ".svg"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub period: String,
    pub group: String,
    pub name: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default)]
    pub default_hidden: bool,
    #[serde(default)]
    pub countdown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shop: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskList {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz: Option<String>,
    pub reset: Reset,
    pub groups: Vec<Group>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplaceOutcome {
    Replaced,
    Rejected(String),
}

fn valid_hhmm(s: &str) -> bool {
    let Some((h, m)) = s.split_once(':') else {
        return false;
    };
    matches!((h.parse::<u32>(), m.parse::<u32>()), (Ok(h), Ok(m)) if h < 24 && m < 60)
        && h.len() == 2
        && m.len() == 2
}

fn valid_icon(path: &str) -> bool {
    path.starts_with(ALLOWED_ICON_PREFIX)
        && !path.contains("..")
        && ALLOWED_ICON_EXTS.iter().any(|e| path.ends_with(e))
}

pub fn parse_and_validate(raw: &str) -> Result<TaskList, String> {
    let list: TaskList =
        serde_json::from_str(raw).map_err(|e| format!("JSON 파싱 실패: {e}"))?;
    validate(&list)?;
    Ok(list)
}

pub fn validate(list: &TaskList) -> Result<(), String> {
    if list.version < 1 {
        return Err("version 은 1 이상이어야 함".into());
    }
    if list.reset.hour > 23 {
        return Err("reset.hour 범위 초과".into());
    }
    if list.reset.wday > 6 {
        return Err("reset.wday 범위 초과".into());
    }
    if crate::schedule::biweekly_period_start(crate::schedule::now_kst(), &list.reset.biweekly_anchor)
        .is_none()
    {
        return Err("reset.biweekly_anchor 형식 오류".into());
    }

    if list.groups.is_empty() {
        return Err("groups 가 비어 있음".into());
    }
    let mut group_ids = std::collections::HashSet::new();
    for g in &list.groups {
        if g.id.trim().is_empty() || g.name.trim().is_empty() {
            return Err("group 의 id·name 은 비어 있을 수 없음".into());
        }
        if !group_ids.insert(g.id.as_str()) {
            return Err(format!("group id 중복: {}", g.id));
        }
    }

    if list.items.is_empty() {
        return Err("items 가 비어 있음".into());
    }
    let mut item_ids = std::collections::HashSet::new();
    for it in &list.items {
        if it.id.trim().is_empty() {
            return Err("item id 가 비어 있음".into());
        }
        if !item_ids.insert(it.id.as_str()) {
            return Err(format!("item id 중복: {}", it.id));
        }
        if !ALLOWED_PERIODS.contains(&it.period.as_str()) {
            return Err(format!("알 수 없는 period: {} ({})", it.period, it.id));
        }
        if !group_ids.contains(it.group.as_str()) {
            return Err(format!("item {} 의 group {} 이 groups 에 없음", it.id, it.group));
        }
        if it.name.trim().is_empty() {
            return Err(format!("item {} 의 name 이 비어 있음", it.id));
        }
        if let Some(icon) = &it.icon {
            if !valid_icon(icon) {
                return Err(format!("item {} 의 icon 경로가 허용 범위 밖: {}", it.id, icon));
            }
        }
        if let Some(link) = &it.link {
            if !link.starts_with('/') || link.starts_with("//") {
                return Err(format!("item {} 의 link 는 사이트 내부 경로여야 함", it.id));
            }
        }
        if let Some(time) = &it.time {
            if !valid_hhmm(time) {
                return Err(format!("item {} 의 time 형식 오류: {}", it.id, time));
            }
        }
        if let Some(days) = &it.days {
            if days.iter().any(|d| *d > 6) {
                return Err(format!("item {} 의 days 범위 초과", it.id));
            }
        }
        if let Some(shop) = &it.shop {
            if shop.is_empty() || !shop.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("item {} 의 shop id 는 숫자 문자열이어야 함: {}", it.id, shop));
            }
        }
    }
    Ok(())
}

pub fn replace_if_valid(current: TaskList, raw: &str) -> (TaskList, ReplaceOutcome) {
    match parse_and_validate(raw) {
        Ok(new) => (new, ReplaceOutcome::Replaced),
        Err(e) => (current, ReplaceOutcome::Rejected(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = include_str!("../default_tasks.json");

    fn default_list() -> TaskList {
        parse_and_validate(DEFAULT).expect("번들 기본 목록은 유효해야 함")
    }

    #[test]
    fn served_list_is_valid() {
        if let Ok(path) = std::env::var("KK_SERVED_LIST") {
            let raw = std::fs::read_to_string(&path).unwrap();
            assert_eq!(parse_and_validate(&raw).unwrap(), default_list());
        }
    }

    #[test]
    fn bundled_default_is_valid() {
        let list = default_list();
        assert_eq!(list.version, 2);
        assert!(!list.groups.is_empty());
        assert!(!list.items.is_empty());
        assert!(list.items.iter().any(|it| it.id == "d-mission"));
        assert!(list.items.iter().any(|it| it.id == "b-assembly"));
    }

    #[test]
    fn rejects_unknown_group() {
        let mut list = default_list();
        list.items[0].group = "없는그룹".into();
        assert!(validate(&list).is_err());
    }

    #[test]
    fn rejects_duplicate_item_id() {
        let mut list = default_list();
        let dup = list.items[1].id.clone();
        list.items[0].id = dup;
        assert!(validate(&list).is_err());
    }

    #[test]
    fn rejects_bad_period() {
        let mut list = default_list();
        list.items[0].period = "yearly".into();
        assert!(validate(&list).is_err());
    }

    #[test]
    fn rejects_offsite_icon() {
        let mut list = default_list();
        list.items[0].icon = Some("https://evil.example/x.png".into());
        assert!(validate(&list).is_err());
    }

    #[test]
    fn rejects_icon_traversal() {
        let mut list = default_list();
        list.items[0].icon = Some("/assets/../../secret.webp".into());
        assert!(validate(&list).is_err());
    }

    #[test]
    fn rejects_external_link() {
        let mut list = default_list();
        list.items[0].link = Some("https://evil.example/".into());
        assert!(validate(&list).is_err());
    }

    #[test]
    fn rejects_bad_time() {
        let mut list = default_list();
        list.items[0].time = Some("25:99".into());
        assert!(validate(&list).is_err());
    }

    #[test]
    fn hhmm_shape() {
        assert!(valid_hhmm("05:00"));
        assert!(valid_hhmm("23:59"));
        assert!(!valid_hhmm("5:00"));
        assert!(!valid_hhmm("24:00"));
        assert!(!valid_hhmm("12:60"));
        assert!(!valid_hhmm("abc"));
    }

    #[test]
    fn replace_keeps_current_on_invalid() {
        let current = default_list();
        let (kept, outcome) = replace_if_valid(current.clone(), "{ not json");
        assert_eq!(kept, current);
        assert!(matches!(outcome, ReplaceOutcome::Rejected(_)));
    }

    #[test]
    fn replace_swaps_on_valid() {
        let current = default_list();
        let raw = DEFAULT;
        let (new, outcome) = replace_if_valid(current, raw);
        assert_eq!(outcome, ReplaceOutcome::Replaced);
        assert!(!new.items.is_empty());
    }

    #[test]
    fn default_has_countdown() {
        let list = default_list();
        let boss = list.items.iter().find(|it| it.id == "d-fieldboss").unwrap();
        assert!(boss.countdown);
        let fall = list.items.iter().find(|it| it.id == "d-interserver").unwrap();
        assert!(fall.countdown);
    }

    #[test]
    fn ignores_legacy_stars_hint_fields() {
        let raw = r#"{"version":2,"tz":"Asia/Seoul","reset":{"hour":5,"wday":2,"biweekly_anchor":"2026-12-16T05:00"},
            "groups":[{"id":"g","name":"묶음"}],
            "items":[{"id":"x","period":"daily","group":"g","name":"테스트","stars":5,"hint":[{"text":"60분"}]}]}"#;
        let list = parse_and_validate(raw).expect("옛 칸은 무시하고 통과해야 함");
        assert_eq!(list.items[0].id, "x");
    }

    #[test]
    fn default_shop_items_have_shop_id() {
        let list = default_list();
        let fairy = list.items.iter().find(|it| it.id == "d-shop-fairy").unwrap();
        assert_eq!(fairy.shop.as_deref(), Some("3201123"));
        let shop_rows = list.items.iter().filter(|it| it.group == "shop").count();
        let with_shop = list.items.iter().filter(|it| it.shop.is_some()).count();
        assert_eq!(shop_rows, with_shop);
    }

    #[test]
    fn rejects_non_digit_shop() {
        let mut list = default_list();
        list.items[0].shop = Some("abc".into());
        assert!(validate(&list).is_err());
        list.items[0].shop = Some(String::new());
        assert!(validate(&list).is_err());
    }

    #[test]
    fn accepts_old_json_without_countdown() {
        let raw = r#"{
            "version": 2, "tz": "Asia/Seoul",
            "reset": {"hour": 5, "wday": 2, "biweekly_anchor": "2026-12-16T05:00"},
            "groups": [{"id": "g", "name": "묶음"}],
            "items": [{"id": "x", "period": "daily", "group": "g", "name": "옛 항목", "desc": "설명"}]
        }"#;
        let list = parse_and_validate(raw).expect("옛 JSON 도 유효해야 함");
        assert!(!list.items[0].countdown);
        assert!(list.items[0].shop.is_none());
    }
}

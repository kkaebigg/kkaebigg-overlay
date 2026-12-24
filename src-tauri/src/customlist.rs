// 사용자가 직접 만든 할 일 항목(custom). 원격 목록(tasklist)과 따로 저장하고,
// 화면에 줄 때만 merge() 로 합친다. 순수 로직(Tauri 의존 없음)이라 단위 시험이 쉽다.
//
// 저장 위치는 Settings 의 새 필드 `custom: Vec<CustomItem>` (lib.rs 담당자가 끼워 넣는다).
// id 는 "u-" 로 시작한다(프런트가 만든다). 타이핑한 상위 카테고리는 group 이 "ug-" 로 시작하고
// group_name 에 보일 이름을 담는다. 기본 카테고리를 고른 경우 group 은 그 기본 group id,
// group_name 에는 고를 때의 이름을 함께 담아 두어(원격에서 그 그룹이 사라져도 항목이 사라지지 않게) 쓴다.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize};

use crate::tasklist::{Group, Item, TaskList};

/// 사용자 항목 id 접두사.
pub const CUSTOM_ID_PREFIX: &str = "u-";
/// 직접 입력한(타이핑) 카테고리의 group id 접두사.
pub const TYPED_GROUP_PREFIX: &str = "ug-";
/// 사용자 항목 최대 개수.
pub const MAX_CUSTOM_ITEMS: usize = 100;

const MAX_ID_LEN: usize = 64;
const MAX_NAME: usize = 60;
const MAX_DESC: usize = 200;
const MAX_GROUP_NAME: usize = 40;

const ALLOWED_PERIODS: [&str; 4] = ["daily", "weekly", "biweekly", "monthly"];
const ALLOWED_ICON_PREFIX: &str = "/assets/";
const ALLOWED_ICON_EXTS: [&str; 4] = [".webp", ".png", ".jpg", ".svg"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomItem {
    pub id: String,
    pub period: String,
    /// 기본 group id, 또는 직접 입력 카테고리면 "ug-..." .
    pub group: String,
    /// 화면에 보일 카테고리 이름. 직접 입력 카테고리의 이름이자,
    /// 기본 카테고리가 원격에서 사라졌을 때의 대체 이름이기도 하다.
    #[serde(default)]
    pub group_name: String,
    pub name: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

fn valid_icon(path: &str) -> bool {
    path.starts_with(ALLOWED_ICON_PREFIX)
        && !path.contains("..")
        && ALLOWED_ICON_EXTS.iter().any(|e| path.ends_with(e))
}

impl CustomItem {
    /// 앞뒤 공백을 다듬고 빈 아이콘은 None 으로. 저장·검증 전에 한 번 거친다.
    pub fn normalized(mut self) -> Self {
        self.id = self.id.trim().to_string();
        self.period = self.period.trim().to_string();
        self.group = self.group.trim().to_string();
        self.group_name = self.group_name.trim().to_string();
        self.name = self.name.trim().to_string();
        self.desc = self.desc.trim().to_string();
        self.icon = self
            .icon
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }

    /// 타이핑한(직접 입력) 카테고리인지.
    pub fn is_typed_group(&self) -> bool {
        self.group.starts_with(TYPED_GROUP_PREFIX)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.id.starts_with(CUSTOM_ID_PREFIX) || self.id.len() <= CUSTOM_ID_PREFIX.len() {
            return Err("항목 id 는 'u-' 로 시작해야 해요.".into());
        }
        if self.id.len() > MAX_ID_LEN || has_control(&self.id) {
            return Err("항목 id 형식이 올바르지 않아요.".into());
        }
        if !ALLOWED_PERIODS.contains(&self.period.as_str()) {
            return Err("주기를 골라 주세요.".into());
        }
        if self.group.trim().is_empty() || self.group.len() > MAX_ID_LEN || has_control(&self.group) {
            return Err("카테고리가 올바르지 않아요.".into());
        }
        if self.group_name.trim().is_empty() {
            return Err("카테고리 이름을 적어 주세요.".into());
        }
        if self.group_name.chars().count() > MAX_GROUP_NAME || has_control(&self.group_name) {
            return Err("카테고리 이름이 너무 길어요.".into());
        }
        if self.name.trim().is_empty() {
            return Err("제목을 적어 주세요.".into());
        }
        if self.name.chars().count() > MAX_NAME || has_control(&self.name) {
            return Err("제목이 너무 길어요.".into());
        }
        if self.desc.chars().count() > MAX_DESC || has_control(&self.desc) {
            return Err("설명이 너무 길어요.".into());
        }
        if let Some(icon) = &self.icon {
            if !valid_icon(icon) {
                return Err("아이콘 경로가 허용 범위 밖이에요.".into());
            }
        }
        Ok(())
    }
}

/// custom 항목의 카테고리를 out 안에서 확정하고(필요하면 그룹을 추가) 그 group id 를 돌려준다.
fn resolve_group(out: &mut TaskList, ci: &CustomItem) -> String {
    if ci.is_typed_group() {
        // 같은 이름의 그룹(기본이든, 먼저 추가된 타이핑 그룹이든)이 이미 있으면 그걸 재사용한다.
        // → "같은 이름을 다시 쓰면 한 카테고리로", "기본과 같은 이름이면 기본 카테고리로".
        if let Some(g) = out.groups.iter().find(|g| g.name == ci.group_name) {
            return g.id.clone();
        }
        out.groups.push(Group {
            id: ci.group.clone(),
            name: ci.group_name.clone(),
        });
        ci.group.clone()
    } else if out.groups.iter().any(|g| g.id == ci.group) {
        ci.group.clone()
    } else {
        // 기본 카테고리가 원격에서 사라진 경우: 항목이 사라지지 않도록 그룹을 되살린다.
        let name = if ci.group_name.trim().is_empty() {
            ci.group.clone()
        } else {
            ci.group_name.clone()
        };
        out.groups.push(Group {
            id: ci.group.clone(),
            name,
        });
        ci.group.clone()
    }
}

/// 원격/기본 목록 tasks 에 사용자 항목을 합친 목록을 만든다.
/// - 사용자 항목은 각 카테고리의 맨 끝에 붙는다.
/// - 타이핑한 카테고리는 그룹 목록 끝에 추가된다.
/// - 기본 카테고리가 원격에서 사라져도 항목은 사라지지 않는다.
/// - 결과는 tasklist::validate 를 통과한다. custom 이 비면 원본을 그대로 돌려준다.
pub fn merge(tasks: &TaskList, custom: &[CustomItem]) -> TaskList {
    if custom.is_empty() {
        return tasks.clone();
    }
    let mut out = tasks.clone();
    let mut seen_ids: HashSet<String> = out.items.iter().map(|i| i.id.clone()).collect();
    for ci in custom {
        let ci = ci.clone().normalized();
        // 깨진 항목 하나가 전체 목록을 무너뜨리지 않도록 조용히 건너뛴다.
        if ci.validate().is_err() || seen_ids.contains(&ci.id) {
            continue;
        }
        let gid = resolve_group(&mut out, &ci);
        let item = Item {
            id: ci.id.clone(),
            period: ci.period.clone(),
            group: gid,
            name: ci.name.clone(),
            desc: ci.desc.clone(),
            icon: ci.icon.clone(),
            link: None,
            link_label: None,
            days: None,
            time: None,
            default_hidden: false,
            countdown: false,
            shop: None,
        };
        match out.items.iter().rposition(|x| x.group == item.group) {
            Some(p) => out.items.insert(p + 1, item),
            None => out.items.push(item),
        }
        seen_ids.insert(ci.id);
    }
    out
}

/// 추가·수정. id 가 이미 있으면 그 항목을 교체, 없으면 끝에 추가한다.
pub fn upsert(list: &mut Vec<CustomItem>, item: CustomItem) -> Result<CustomItem, String> {
    let item = item.normalized();
    item.validate()?;
    if let Some(slot) = list.iter_mut().find(|x| x.id == item.id) {
        *slot = item.clone();
    } else {
        if list.len() >= MAX_CUSTOM_ITEMS {
            return Err(format!("항목은 최대 {MAX_CUSTOM_ITEMS}개까지 추가할 수 있어요."));
        }
        list.push(item.clone());
    }
    Ok(item)
}

/// id 로 삭제. 지웠으면 true.
pub fn delete(list: &mut Vec<CustomItem>, id: &str) -> bool {
    let before = list.len();
    list.retain(|x| x.id != id);
    before != list.len()
}

/// 저장된 custom 목록을 너그럽게 읽는다. 배열이 아니거나 일부 항목이 깨져 있어도
/// 성한 항목만 살려서 돌려주고, 설정 파일 전체가 버려지지 않게 한다.
/// Settings 필드에 `#[serde(default, deserialize_with = "customlist::deserialize_tolerant")]` 로 붙인다.
pub fn deserialize_tolerant<'de, D>(d: D) -> Result<Vec<CustomItem>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(d).unwrap_or(serde_json::Value::Null);
    Ok(sanitize(val))
}

/// serde_json::Value 에서 성한 CustomItem 만 추려 낸다(중복 id·과다 개수 제거).
pub fn sanitize(val: serde_json::Value) -> Vec<CustomItem> {
    let arr = match val {
        serde_json::Value::Array(a) => a,
        _ => return Vec::new(),
    };
    let mut out: Vec<CustomItem> = Vec::new();
    let mut seen = HashSet::new();
    for v in arr {
        if out.len() >= MAX_CUSTOM_ITEMS {
            break;
        }
        let Ok(ci) = serde_json::from_value::<CustomItem>(v) else {
            continue;
        };
        let ci = ci.normalized();
        if ci.validate().is_err() {
            continue;
        }
        if seen.insert(ci.id.clone()) {
            out.push(ci);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasklist;

    const DEFAULT: &str = include_str!("../default_tasks.json");

    fn base() -> TaskList {
        tasklist::parse_and_validate(DEFAULT).expect("번들 기본 목록은 유효")
    }

    fn item(id: &str, group: &str, group_name: &str) -> CustomItem {
        CustomItem {
            id: id.into(),
            period: "daily".into(),
            group: group.into(),
            group_name: group_name.into(),
            name: "내 할 일".into(),
            desc: "설명".into(),
            icon: None,
        }
    }

    #[test]
    fn empty_custom_returns_original() {
        let b = base();
        assert_eq!(merge(&b, &[]), b);
    }

    #[test]
    fn merge_output_is_valid_and_appends_to_group() {
        let b = base();
        let merged = merge(&b, &[item("u-1", "mission", "임무")]);
        tasklist::validate(&merged).expect("합친 목록은 유효해야 함");
        assert_eq!(merged.items.len(), b.items.len() + 1);
        // mission 그룹 마지막 뒤에, 다음 그룹 앞에 들어간다.
        let idx = merged.items.iter().position(|i| i.id == "u-1").unwrap();
        assert_eq!(merged.items[idx].group, "mission");
        assert_eq!(merged.items[idx - 1].group, "mission");
    }

    #[test]
    fn typed_group_is_added_at_end() {
        let b = base();
        let merged = merge(&b, &[item("u-1", "ug-abc", "내 분류")]);
        tasklist::validate(&merged).unwrap();
        assert_eq!(merged.groups.last().unwrap().name, "내 분류");
        assert!(merged.items.iter().any(|i| i.id == "u-1" && i.group == "ug-abc"));
    }

    #[test]
    fn same_typed_name_reuses_one_category() {
        let b = base();
        let merged = merge(
            &b,
            &[item("u-1", "ug-a", "내 분류"), item("u-2", "ug-b", "내 분류")],
        );
        tasklist::validate(&merged).unwrap();
        let g1 = &merged.items.iter().find(|i| i.id == "u-1").unwrap().group;
        let g2 = &merged.items.iter().find(|i| i.id == "u-2").unwrap().group;
        assert_eq!(g1, g2);
        let added = merged.groups.iter().filter(|g| g.name == "내 분류").count();
        assert_eq!(added, 1);
    }

    #[test]
    fn typed_name_equal_to_default_uses_default() {
        let b = base();
        // "임무" 는 기본 카테고리(id=mission). 타이핑으로 같은 이름을 쓰면 기본 것을 쓴다.
        let merged = merge(&b, &[item("u-1", "ug-x", "임무")]);
        let g = &merged.items.iter().find(|i| i.id == "u-1").unwrap().group;
        assert_eq!(g, "mission");
        assert!(!merged.groups.iter().any(|g| g.id == "ug-x"));
    }

    #[test]
    fn item_survives_when_base_group_disappears() {
        let mut b = base();
        // 원격에서 mission 그룹과 그 항목들이 사라진 상황을 흉내 낸다.
        b.items.retain(|i| i.group != "mission");
        b.groups.retain(|g| g.id != "mission");
        let mut ci = item("u-1", "mission", "임무");
        ci.period = "weekly".into();
        let merged = merge(&b, &[ci]);
        tasklist::validate(&merged).expect("되살린 그룹으로 유효해야 함");
        let it = merged.items.iter().find(|i| i.id == "u-1").unwrap();
        assert_eq!(it.group, "mission");
        assert_eq!(merged.groups.iter().find(|g| g.id == "mission").unwrap().name, "임무");
    }

    #[test]
    fn merge_skips_duplicate_and_invalid() {
        let b = base();
        let dup_default = item("d-mission", "mission", "임무"); // 기본 항목 id 와 충돌
        let bad = item("x-1", "mission", "임무"); // id 가 u- 로 시작 안 함
        let good = item("u-ok", "mission", "임무");
        let merged = merge(&b, &[dup_default, bad, good]);
        tasklist::validate(&merged).unwrap();
        assert_eq!(merged.items.iter().filter(|i| i.id == "d-mission").count(), 1);
        assert!(!merged.items.iter().any(|i| i.id == "x-1"));
        assert!(merged.items.iter().any(|i| i.id == "u-ok"));
    }

    #[test]
    fn upsert_adds_then_replaces() {
        let mut list = vec![];
        let saved = upsert(&mut list, item("u-1", "mission", "임무")).unwrap();
        assert_eq!(saved.id, "u-1");
        assert_eq!(list.len(), 1);
        let mut edited = item("u-1", "ug-x", "새 분류");
        edited.name = "바뀐 제목".into();
        upsert(&mut list, edited).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "바뀐 제목");
    }

    #[test]
    fn upsert_rejects_invalid_and_overflow() {
        let mut list = vec![];
        let mut bad = item("u-1", "mission", "임무");
        bad.name = "   ".into();
        assert!(upsert(&mut list, bad).is_err());
        for i in 0..MAX_CUSTOM_ITEMS {
            upsert(&mut list, item(&format!("u-{i}"), "mission", "임무")).unwrap();
        }
        assert!(upsert(&mut list, item("u-over", "mission", "임무")).is_err());
    }

    #[test]
    fn delete_removes() {
        let mut list = vec![item("u-1", "mission", "임무"), item("u-2", "mission", "임무")];
        assert!(delete(&mut list, "u-1"));
        assert!(!delete(&mut list, "nope"));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn normalized_trims_and_drops_empty_icon() {
        let mut ci = item("  u-1  ", "  mission  ", "  임무  ");
        ci.name = "  제목  ".into();
        ci.icon = Some("   ".into());
        let n = ci.normalized();
        assert_eq!(n.id, "u-1");
        assert_eq!(n.name, "제목");
        assert!(n.icon.is_none());
    }

    #[test]
    fn validate_rejects_bad_icon_and_control_chars() {
        let mut ci = item("u-1", "mission", "임무");
        ci.icon = Some("https://evil/x.png".into());
        assert!(ci.clone().normalized().validate().is_err());
        ci.icon = Some("/assets/../secret.webp".into());
        assert!(ci.clone().normalized().validate().is_err());
        ci.icon = Some("/assets/home-menu/scheduler.webp".into());
        ci.name = "제\u{7}목".into();
        assert!(ci.normalized().validate().is_err());
    }

    #[test]
    fn sanitize_drops_bad_entries_keeps_good() {
        let raw = serde_json::json!([
            {"id":"u-1","period":"daily","group":"mission","group_name":"임무","name":"좋음"},
            {"id":"bad","period":"daily","group":"mission","group_name":"임무","name":"접두사틀림"},
            {"id":"u-2","period":"yearly","group":"mission","group_name":"임무","name":"주기틀림"},
            {"nonsense":true},
            {"id":"u-1","period":"daily","group":"mission","group_name":"임무","name":"중복"}
        ]);
        let got = sanitize(raw);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "u-1");
        assert_eq!(got[0].name, "좋음");
    }

    #[test]
    fn sanitize_non_array_is_empty() {
        assert!(sanitize(serde_json::json!({"a":1})).is_empty());
        assert!(sanitize(serde_json::Value::Null).is_empty());
    }

    #[test]
    fn merge_then_validate_with_icon() {
        let b = base();
        let mut ci = item("u-ico", "event", "이벤트");
        ci.icon = Some("/assets/shop-value/100000121.webp".into());
        ci.period = "weekly".into();
        let merged = merge(&b, &[ci]);
        tasklist::validate(&merged).unwrap();
        let it = merged.items.iter().find(|i| i.id == "u-ico").unwrap();
        assert_eq!(it.icon.as_deref(), Some("/assets/shop-value/100000121.webp"));
    }
}

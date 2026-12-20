//! 아이콘은 실행 중 kkaebigg.com 에서 받으므로 경로는 /assets/ 만 허용한다.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

const ALLOWED_ICON_PREFIX: &str = "/assets/";
const ALLOWED_ICON_EXTS: [&str; 4] = [".webp", ".png", ".jpg", ".svg"];
const ALLOWED_BOX_KINDS: [&str; 3] = ["select", "random", "whole"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Price {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub name: String,
    pub amount: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShopItem {
    pub id: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub grade: String,
    pub price: Price,
    #[serde(default)]
    pub per: String,
    #[serde(default)]
    pub limit: i64,
    #[serde(default = "one")]
    pub bundle: i64,
    #[serde(default, rename = "box", skip_serializing_if = "Option::is_none")]
    pub box_id: Option<String>,
}

fn one() -> i64 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shop {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npc: Option<String>,
    pub items: Vec<ShopItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BoxItem {
    pub n: String,
    #[serde(default)]
    pub g: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub letter: String,
    #[serde(default)]
    pub amt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BoxDef {
    pub kind: String,
    pub items: Vec<BoxItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shops {
    pub version: u32,
    pub shops: HashMap<String, Shop>,
    #[serde(default)]
    pub boxes: HashMap<String, BoxDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplaceOutcome {
    Replaced,
    Rejected(String),
}

fn valid_icon(path: &str) -> bool {
    path.starts_with(ALLOWED_ICON_PREFIX)
        && !path.contains("..")
        && ALLOWED_ICON_EXTS.iter().any(|e| path.ends_with(e))
}

pub fn parse_and_validate(raw: &str) -> Result<Shops, String> {
    let shops: Shops = serde_json::from_str(raw).map_err(|e| format!("JSON 파싱 실패: {e}"))?;
    validate(&shops)?;
    Ok(shops)
}

pub fn validate(data: &Shops) -> Result<(), String> {
    if data.version != 1 {
        return Err("version 은 1 이어야 함".into());
    }
    if data.shops.is_empty() {
        return Err("shops 가 비어 있음".into());
    }
    for (key, shop) in &data.shops {
        if shop.id.trim().is_empty() {
            return Err(format!("상점 {key} 의 id 가 비어 있음"));
        }
        if shop.name.trim().is_empty() {
            return Err(format!("상점 {key} 의 name 이 비어 있음"));
        }
        if shop.items.is_empty() {
            return Err(format!("상점 {key} 의 items 가 비어 있음"));
        }
        for it in &shop.items {
            if it.name.trim().is_empty() {
                return Err(format!("상점 {key} 에 이름 없는 품목"));
            }
            if let Some(icon) = &it.icon {
                if !valid_icon(icon) {
                    return Err(format!("상점 {key} 품목 아이콘 경로 허용 밖: {icon}"));
                }
            }
            if let Some(icon) = &it.price.icon {
                if !valid_icon(icon) {
                    return Err(format!("상점 {key} 가격 아이콘 경로 허용 밖: {icon}"));
                }
            }
            if let Some(bid) = &it.box_id {
                if !data.boxes.contains_key(bid) {
                    return Err(format!("상점 {key} 품목의 상자 {bid} 가 boxes 에 없음"));
                }
            }
        }
    }
    for (bid, b) in &data.boxes {
        if !ALLOWED_BOX_KINDS.contains(&b.kind.as_str()) {
            return Err(format!("상자 {bid} 의 kind 알 수 없음: {}", b.kind));
        }
        if b.items.is_empty() {
            return Err(format!("상자 {bid} 의 items 가 비어 있음"));
        }
        for e in &b.items {
            if e.n.trim().is_empty() {
                return Err(format!("상자 {bid} 에 이름 없는 내용물"));
            }
            if let Some(icon) = &e.icon {
                if !valid_icon(icon) {
                    return Err(format!("상자 {bid} 내용물 아이콘 경로 허용 밖: {icon}"));
                }
            }
        }
    }
    Ok(())
}

pub fn replace_if_valid(current: Shops, raw: &str) -> (Shops, ReplaceOutcome) {
    match parse_and_validate(raw) {
        Ok(new) => (new, ReplaceOutcome::Replaced),
        Err(e) => (current, ReplaceOutcome::Rejected(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = include_str!("../default_shops.json");

    fn default_shops() -> Shops {
        parse_and_validate(DEFAULT).expect("번들 기본 상점본은 유효해야 함")
    }

    #[test]
    fn bundled_default_is_valid() {
        let d = default_shops();
        assert_eq!(d.version, 1);
        assert_eq!(d.shops.len(), 11);
        let fairy = d.shops.get("3201123").expect("전래동화 상점");
        assert_eq!(fairy.items.len(), 12);
    }

    #[test]
    fn every_box_ref_resolves() {
        let d = default_shops();
        for shop in d.shops.values() {
            for it in &shop.items {
                if let Some(bid) = &it.box_id {
                    assert!(d.boxes.contains_key(bid), "상자 {bid} 미해결");
                }
            }
        }
    }

    #[test]
    fn rejects_offsite_item_icon() {
        let mut d = default_shops();
        let shop = d.shops.values_mut().next().unwrap();
        shop.items[0].icon = Some("https://evil.example/x.png".into());
        assert!(validate(&d).is_err());
    }

    #[test]
    fn rejects_icon_traversal() {
        let mut d = default_shops();
        let shop = d.shops.values_mut().next().unwrap();
        shop.items[0].icon = Some("/assets/../../secret.webp".into());
        assert!(validate(&d).is_err());
    }

    #[test]
    fn rejects_dangling_box_ref() {
        let mut d = default_shops();
        let shop = d.shops.values_mut().next().unwrap();
        shop.items[0].box_id = Some("없는상자".into());
        assert!(validate(&d).is_err());
    }

    #[test]
    fn rejects_unknown_box_kind() {
        let mut d = default_shops();
        if let Some(b) = d.boxes.values_mut().next() {
            b.kind = "mystery".into();
            assert!(validate(&d).is_err());
        }
    }

    #[test]
    fn rejects_bad_version() {
        let mut d = default_shops();
        d.version = 2;
        assert!(validate(&d).is_err());
    }

    #[test]
    fn replace_keeps_current_on_invalid() {
        let current = default_shops();
        let (kept, outcome) = replace_if_valid(current.clone(), "{ not json");
        assert_eq!(kept, current);
        assert!(matches!(outcome, ReplaceOutcome::Rejected(_)));
    }

    #[test]
    fn replace_swaps_on_valid() {
        let current = default_shops();
        let (new, outcome) = replace_if_valid(current, DEFAULT);
        assert_eq!(outcome, ReplaceOutcome::Replaced);
        assert_eq!(new.shops.len(), 11);
    }

    #[test]
    fn missing_bundle_defaults_to_one() {
        let raw = r#"{"version":1,"shops":{"s":{"id":"s","name":"가게","items":[
            {"id":1,"name":"물건","price":{"name":"엽전","amount":10}}]}}}"#;
        let d = parse_and_validate(raw).expect("bundle 없는 최소 JSON 도 유효");
        assert_eq!(d.shops["s"].items[0].bundle, 1);
        assert_eq!(d.shops["s"].items[0].limit, 0);
        assert!(d.shops["s"].items[0].box_id.is_none());
    }
}

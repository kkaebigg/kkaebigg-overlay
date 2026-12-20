
use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::shops::Shops;
use crate::tasklist::TaskList;

pub const DEFAULT_HOTKEY: &str = "Alt+Shift+K";
pub const DEFAULT_SHOP_SIDE: &str = "left";
const MIN_OPACITY: f64 = 0.30;
const MAX_OPACITY: f64 = 1.0;
// 새 설치는 배경이 완전히 불투명(슬라이더 최대)한 상태로 시작한다.
const DEFAULT_OPACITY: f64 = MAX_OPACITY;

pub fn clamp_opacity(v: f64) -> f64 {
    if v.is_nan() {
        DEFAULT_OPACITY
    } else {
        v.clamp(MIN_OPACITY, MAX_OPACITY)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub bounds: Option<Rect>,
    pub opacity: f64,
    pub always_on_top: bool,
    pub autostart: bool,
    pub no_activate: bool,
    pub hotkey: String,
    pub checks: HashMap<String, i64>,
    pub cached_list: Option<TaskList>,
    pub visibility: HashMap<String, bool>,
    pub shop_side: String,
    pub cached_shops: Option<Shops>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bounds: None,
            opacity: DEFAULT_OPACITY,
            always_on_top: true,
            autostart: false,
            no_activate: false,
            hotkey: DEFAULT_HOTKEY.to_string(),
            checks: HashMap::new(),
            cached_list: None,
            visibility: HashMap::new(),
            shop_side: DEFAULT_SHOP_SIDE.to_string(),
            cached_shops: None,
        }
    }
}

impl Settings {
    pub fn normalized(mut self) -> Self {
        self.opacity = clamp_opacity(self.opacity);
        if self.hotkey.trim().is_empty() {
            self.hotkey = DEFAULT_HOTKEY.to_string();
        }
        if self.shop_side != "left" && self.shop_side != "right" {
            self.shop_side = DEFAULT_SHOP_SIDE.to_string();
        }
        self
    }
}

pub fn load(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Settings>(&text)
            .map(Settings::normalized)
            .unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("kkoverlay_test_{}_{}", std::process::id(), name));
        p.push("settings.json");
        p
    }

    #[test]
    fn missing_file_is_default() {
        let p = tmp("missing");
        let _ = std::fs::remove_file(&p);
        assert_eq!(load(&p), Settings::default());
    }

    #[test]
    fn corrupt_file_is_default() {
        let p = tmp("corrupt");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(load(&p), Settings::default());
    }

    #[test]
    fn round_trip() {
        let p = tmp("roundtrip");
        let mut checks = HashMap::new();
        checks.insert("d-mission".to_string(), 1_700_000_000);
        let s = Settings {
            opacity: 0.7,
            checks,
            bounds: Some(Rect::new(10, 20, 300, 720)),
            ..Settings::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
    }

    #[test]
    fn opacity_is_clamped() {
        assert_eq!(clamp_opacity(5.0), MAX_OPACITY);
        assert_eq!(clamp_opacity(0.0), MIN_OPACITY);
        assert_eq!(clamp_opacity(f64::NAN), DEFAULT_OPACITY);
    }

    #[test]
    fn new_install_opacity_is_slider_max() {
        assert_eq!(Settings::default().opacity, MAX_OPACITY);
        assert_eq!(MAX_OPACITY, 1.0);
    }

    #[test]
    fn old_config_without_shop_fields_loads_with_defaults() {
        let p = tmp("old_shop");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            r#"{"opacity":0.8,"always_on_top":true,"autostart":false,"no_activate":false,
                "hotkey":"Alt+Shift+K","checks":{},"cached_list":null,"visibility":{}}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(s.shop_side, "left");
        assert!(s.cached_shops.is_none());
        assert_eq!(s.opacity, 0.8);
    }

    #[test]
    fn bad_shop_side_falls_back_to_left() {
        let s = Settings {
            shop_side: "up".into(),
            ..Settings::default()
        }
        .normalized();
        assert_eq!(s.shop_side, "left");
        let r = Settings {
            shop_side: "right".into(),
            ..Settings::default()
        }
        .normalized();
        assert_eq!(r.shop_side, "right");
    }

    #[test]
    fn normalize_fills_empty_hotkey() {
        let s = Settings {
            hotkey: "  ".into(),
            opacity: 9.0,
            ..Settings::default()
        }
        .normalized();
        assert_eq!(s.hotkey, DEFAULT_HOTKEY);
        assert_eq!(s.opacity, MAX_OPACITY);
    }
}

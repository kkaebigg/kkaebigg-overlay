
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
// 새 설치 기본 배경 불투명도(사용자 초기 세팅값 0.63). 슬라이더 범위 0.30~1.0 안.
const DEFAULT_OPACITY: f64 = 0.63;

// 접힌 아이콘 크기(논리 px). 범위 40~128, 새 설치 기본은 40(사용자 초기 세팅값).
pub const DEFAULT_TILE_SIZE: f64 = 40.0;
pub const MIN_TILE_SIZE: f64 = 40.0;
pub const MAX_TILE_SIZE: f64 = 128.0;

// 오버레이 방식. "inside"=게임 창에 붙어 따라가기, "outside"=기존 v1(화면 자유 위치).
pub const MODE_INSIDE: &str = "inside";
pub const MODE_OUTSIDE: &str = "outside";
// 저장값이 없을 때의 기본값. 기존 v1 사용자 동작을 그대로 유지하도록 "게임 밖"으로 시작한다.
pub const DEFAULT_OVERLAY_MODE: &str = MODE_OUTSIDE;

pub fn clamp_opacity(v: f64) -> f64 {
    if v.is_nan() {
        DEFAULT_OPACITY
    } else {
        v.clamp(MIN_OPACITY, MAX_OPACITY)
    }
}

pub fn clamp_tile_size(v: f64) -> f64 {
    if v.is_nan() {
        DEFAULT_TILE_SIZE
    } else {
        v.clamp(MIN_TILE_SIZE, MAX_TILE_SIZE)
    }
}

/// 저장값(없을 수 있음)을 "inside"/"outside" 로 확정한다.
pub fn resolve_overlay_mode(opt: &Option<String>) -> String {
    match opt.as_deref() {
        Some(MODE_INSIDE) => MODE_INSIDE.to_string(),
        Some(MODE_OUTSIDE) => MODE_OUTSIDE.to_string(),
        _ => DEFAULT_OVERLAY_MODE.to_string(),
    }
}

/// 접힌 아이콘의 게임 창 좌상단 기준 상대 위치(물리 px).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GameTile {
    pub rel_x: i32,
    pub rel_y: i32,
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
    pub game_tile: Option<GameTile>,
    // 접힌 아이콘 크기(논리 px). 두 방식 공통.
    pub tile_size: f64,
    // "게임 밖" 방식에서 접힌 아이콘의 화면 절대 위치(물리 px). "게임 안" 위치(game_tile)와 따로 보관.
    pub tile_pos: Option<Rect>,
    // 오버레이 방식. None 이면 빌드별 기본값으로 확정한다.
    pub overlay_mode: Option<String>,
    // 마지막으로 접힌(아이콘) 상태였는지. 다음 실행 때 같은 상태로 복원.
    pub collapsed: bool,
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
            game_tile: None,
            tile_size: DEFAULT_TILE_SIZE,
            tile_pos: None,
            overlay_mode: None,
            collapsed: false,
        }
    }
}

impl Settings {
    pub fn normalized(mut self) -> Self {
        self.opacity = clamp_opacity(self.opacity);
        self.tile_size = clamp_tile_size(self.tile_size);
        if self.hotkey.trim().is_empty() {
            self.hotkey = DEFAULT_HOTKEY.to_string();
        }
        if self.shop_side != "left" && self.shop_side != "right" {
            self.shop_side = DEFAULT_SHOP_SIDE.to_string();
        }
        // 알 수 없는 모드 문자열은 버린다(기본값으로 확정되도록).
        if !matches!(self.overlay_mode.as_deref(), None | Some(MODE_INSIDE) | Some(MODE_OUTSIDE)) {
            self.overlay_mode = None;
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
    fn new_install_opacity_is_default_063() {
        assert_eq!(Settings::default().opacity, DEFAULT_OPACITY);
        assert_eq!(DEFAULT_OPACITY, 0.63);
        // 기본값은 슬라이더 범위 안이라 클램프로 안 바뀐다.
        assert_eq!(clamp_opacity(DEFAULT_OPACITY), DEFAULT_OPACITY);
    }

    #[test]
    fn new_install_tile_size_is_40() {
        assert_eq!(Settings::default().tile_size, 40.0);
        assert_eq!(DEFAULT_TILE_SIZE, MIN_TILE_SIZE);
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
    fn tile_size_is_clamped() {
        assert_eq!(clamp_tile_size(1000.0), MAX_TILE_SIZE);
        assert_eq!(clamp_tile_size(1.0), MIN_TILE_SIZE);
        assert_eq!(clamp_tile_size(f64::NAN), DEFAULT_TILE_SIZE);
        assert_eq!(clamp_tile_size(80.0), 80.0);
    }

    #[test]
    fn overlay_mode_resolves_default_and_known() {
        // 저장값이 없으면 기존 v1 동작(게임 밖)으로 확정된다.
        assert_eq!(DEFAULT_OVERLAY_MODE, MODE_OUTSIDE);
        assert_eq!(resolve_overlay_mode(&Some(MODE_INSIDE.into())), MODE_INSIDE);
        assert_eq!(resolve_overlay_mode(&Some(MODE_OUTSIDE.into())), MODE_OUTSIDE);
        assert_eq!(resolve_overlay_mode(&None), MODE_OUTSIDE);
        assert_eq!(resolve_overlay_mode(&Some("bogus".into())), MODE_OUTSIDE);
    }

    #[test]
    fn v1_config_loads_and_defaults_to_outside() {
        // 실제 v1 설정 파일(v2 필드 없음)을 읽어도 문제없이 이어지고 게임 밖으로 시작한다.
        let p = tmp("v1_real");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            r#"{"bounds":{"x":10,"y":20,"w":274,"h":812},"opacity":1.0,"always_on_top":true,
                "autostart":false,"no_activate":false,"hotkey":"Alt+Shift+K","checks":{},
                "cached_list":null,"visibility":{},"shop_side":"left","cached_shops":null}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(resolve_overlay_mode(&s.overlay_mode), MODE_OUTSIDE);
        assert!(s.game_tile.is_none());
        assert_eq!(s.tile_size, DEFAULT_TILE_SIZE);
        assert_eq!(s.opacity, 1.0);
    }

    #[test]
    fn removed_v2test_field_is_ignored() {
        // 옛 테스트 빌드가 남긴 v2test_tile_reset 필드가 있어도 무시하고 정상 로드한다.
        let p = tmp("old_v2test_field");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            r#"{"opacity":0.63,"hotkey":"Alt+Shift+K","checks":{},"visibility":{},
                "overlay_mode":"inside","collapsed":true,"v2test_tile_reset":true}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(resolve_overlay_mode(&s.overlay_mode), MODE_INSIDE);
        assert!(s.collapsed);
    }

    #[test]
    fn normalize_drops_unknown_mode_and_clamps_tile() {
        let s = Settings {
            overlay_mode: Some("sideways".into()),
            tile_size: 5.0,
            ..Settings::default()
        }
        .normalized();
        assert!(s.overlay_mode.is_none());
        assert_eq!(s.tile_size, MIN_TILE_SIZE);
    }

    #[test]
    fn old_config_without_new_fields_gets_defaults() {
        let p = tmp("old_new_fields");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            r#"{"opacity":0.8,"hotkey":"Alt+Shift+K","checks":{},"visibility":{}}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(s.tile_size, DEFAULT_TILE_SIZE);
        assert!(s.tile_pos.is_none());
        assert!(s.overlay_mode.is_none());
        assert!(!s.collapsed);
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

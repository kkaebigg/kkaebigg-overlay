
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
// 새 설치 기본 배경 불투명도(불투명 100%). 슬라이더 범위 0.30~1.0 안. 깨진 값(NaN)의 대체값도 이 값.
const DEFAULT_OPACITY: f64 = 1.0;

// 접힌 아이콘 크기(논리 px). 범위 40~128, 새 설치 기본은 40(사용자 초기 세팅값).
pub const DEFAULT_TILE_SIZE: f64 = 40.0;
pub const MIN_TILE_SIZE: f64 = 40.0;
pub const MAX_TILE_SIZE: f64 = 128.0;

// 접힌 아이콘 투명도. 완전히 안 보이게는 못 하도록 최소 0.2, 기본은 1.0(진하게).
pub const MIN_TILE_OPACITY: f64 = 0.2;
pub const MAX_TILE_OPACITY: f64 = 1.0;
pub const DEFAULT_TILE_OPACITY: f64 = 1.0;

// 책갈피 탭. "todo"=할 일 목록, "power"=능력치 효율.
pub const TAB_TODO: &str = "todo";
pub const TAB_POWER: &str = "power";
pub const DEFAULT_BOOKMARK_TAB: &str = TAB_TODO;

// 알람 몇 분 전 선택지. 0=시작 시각.
pub const ALARM_LEAD_CHOICES: [u32; 5] = [0, 1, 3, 5, 10];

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

pub fn clamp_tile_opacity(v: f64) -> f64 {
    if v.is_nan() {
        DEFAULT_TILE_OPACITY
    } else {
        v.clamp(MIN_TILE_OPACITY, MAX_TILE_OPACITY)
    }
}

pub fn clamp_volume(v: f64) -> f64 {
    if v.is_nan() {
        0.8
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// 책갈피 탭 문자열을 "todo"/"power" 로 확정한다.
pub fn resolve_bookmark_tab(opt: &str) -> String {
    if opt == TAB_POWER {
        TAB_POWER.to_string()
    } else {
        TAB_TODO.to_string()
    }
}

/// 알람 "몇 분 전" 목록을 허용값(0·1·3·5·10)만 남기고 중복 제거·정렬한다.
pub fn sanitize_leads(leads: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = ALARM_LEAD_CHOICES
        .iter()
        .copied()
        .filter(|c| leads.contains(c))
        .collect();
    out.sort_unstable();
    out
}

/// 알람 설정. 전체·콘텐츠별 켜기, 몇 분 전(여러 개), 팝업/음성 각각, 음량.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AlarmSettings {
    pub master: bool,
    // 콘텐츠 id → 켜짐. 없으면 켜진 것으로 본다.
    pub contents: HashMap<String, bool>,
    pub leads: Vec<u32>,
    pub popup: bool,
    pub voice: bool,
    pub volume: f64,
    // 음성 목소리: "ruri"(기본) 또는 "geonwoo". 옛 설정 파일에 없으면 기본값.
    pub voice_name: String,
    // 규칙(멘트) id → 켜진 몇 분 전 목록. 알람 발화의 실제 근거.
    // None 이면 아직 이행 전(옛 설정) → migrate_rules 로 contents+leads 에서 한 번 옮긴다.
    // contents·leads 는 이행 입력으로만 남겨 둔다(이행 후에는 rules 가 기준).
    #[serde(default)]
    pub rules: Option<HashMap<String, Vec<u32>>>,
}

impl Default for AlarmSettings {
    fn default() -> Self {
        AlarmSettings {
            master: true,
            contents: HashMap::new(),
            leads: vec![0, 5],
            popup: true,
            voice: true,
            volume: 0.7,
            voice_name: "ruri".into(),
            rules: None,
        }
    }
}

impl AlarmSettings {
    pub fn content_on(&self, id: &str) -> bool {
        self.contents.get(id).copied().unwrap_or(true)
    }
    /// 규칙별 몇 분 전 목록(이행됐으면 rules, 아니면 빈 맵). 발화 판정이 쓴다.
    pub fn leads_for(&self, rule_id: &str) -> Vec<u32> {
        match &self.rules {
            Some(m) => m.get(rule_id).cloned().unwrap_or_default(),
            None => Vec::new(),
        }
    }
    /// rules 가 None(옛 설정·새 설치)일 때 contents+leads 에서 규칙별 목록으로 한 번 옮긴다.
    /// 콘텐츠가 켜져 있던 규칙은 그때의 leads, 꺼져 있던 규칙은 빈 목록(줄 꺼짐).
    /// 새 설치는 contents 전부 켜짐·leads=[0,5] 라서 모든 줄이 [0,5] 가 된다.
    /// `rule_defs` = (규칙 id, 콘텐츠 id). 이미 이행됐으면 아무것도 안 한다.
    pub fn migrate_rules(&mut self, rule_defs: &[(String, String)]) {
        if self.rules.is_some() {
            return;
        }
        let base = sanitize_leads(&self.leads);
        let mut m: HashMap<String, Vec<u32>> = HashMap::new();
        for (id, content) in rule_defs {
            let leads = if self.content_on(content) { base.clone() } else { Vec::new() };
            m.insert(id.clone(), leads);
        }
        self.rules = Some(m);
    }
    pub fn normalized(mut self) -> Self {
        self.volume = clamp_volume(self.volume);
        self.leads = sanitize_leads(&self.leads);
        if self.voice_name != "geonwoo" {
            self.voice_name = "ruri".into();
        }
        if let Some(ref mut m) = self.rules {
            for v in m.values_mut() {
                *v = sanitize_leads(v);
            }
        }
        self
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
    // 접힌 아이콘 투명도(0.2~1.0). 접힌 아이콘에만 적용.
    pub tile_opacity: f64,
    // 마지막으로 본 책갈피 탭("todo"/"power").
    pub bookmark_tab: String,
    // v3 책갈피 왼쪽 띠(투명 폭)만큼 저장된 펼침 위치를 한 번만 옮겼는지.
    pub bookmark_migrated: bool,
    // 알람 설정.
    pub alarm: AlarmSettings,
    // 능력치 효율(작업 B)이 쓰는 불투명 JSON 보관함. 본체는 내용을 해석하지 않는다.
    pub power_profile: Option<serde_json::Value>,
    // 사용자가 직접 만든 할 일 항목(작업 C). 원격 목록과 따로 저장하고 화면에 줄 때만 합친다.
    // 깨진 항목이 있어도 성한 것만 살려 설정 파일 전체가 버려지지 않게 너그럽게 읽는다.
    #[serde(default, deserialize_with = "crate::customlist::deserialize_tolerant")]
    pub custom: Vec<crate::customlist::CustomItem>,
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
            tile_opacity: DEFAULT_TILE_OPACITY,
            bookmark_tab: DEFAULT_BOOKMARK_TAB.to_string(),
            bookmark_migrated: false,
            alarm: AlarmSettings::default(),
            power_profile: None,
            custom: Vec::new(),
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
        self.tile_opacity = clamp_tile_opacity(self.tile_opacity);
        self.bookmark_tab = resolve_bookmark_tab(&self.bookmark_tab);
        self.alarm = self.alarm.normalized();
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
    fn new_install_opacity_is_opaque_100() {
        assert_eq!(Settings::default().opacity, DEFAULT_OPACITY);
        assert_eq!(DEFAULT_OPACITY, 1.0);
        // 기본값은 슬라이더 범위 안이라 클램프로 안 바뀐다.
        assert_eq!(clamp_opacity(DEFAULT_OPACITY), DEFAULT_OPACITY);
        // 깨진 값(NaN)의 대체값도 1.0.
        assert_eq!(clamp_opacity(f64::NAN), 1.0);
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
    fn v2_config_keeps_checks_positions_and_gets_v3_defaults() {
        // 실제 v2 설정(알람·탭·투명도 필드 없음)을 읽어도 체크·위치가 그대로 남고,
        // v3 새 필드는 기본값으로 채워진다.
        let p = tmp("v2_real");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            r#"{"bounds":{"x":10,"y":20,"w":289,"h":812},"opacity":0.63,"always_on_top":true,
                "autostart":false,"no_activate":true,"hotkey":"Alt+Shift+K",
                "checks":{"d-mission":1700000000},"cached_list":null,
                "visibility":{"d-raid":false},"shop_side":"right","cached_shops":null,
                "game_tile":{"rel_x":16,"rel_y":200},"tile_size":64,
                "tile_pos":{"x":5,"y":6,"w":64,"h":64},"overlay_mode":"inside","collapsed":true}"#,
        )
        .unwrap();
        let s = load(&p);
        // v2 값 보존
        assert_eq!(s.checks.get("d-mission"), Some(&1_700_000_000));
        assert_eq!(s.visibility.get("d-raid"), Some(&false));
        assert_eq!(s.bounds, Some(Rect::new(10, 20, 289, 812)));
        assert_eq!(s.tile_pos, Some(Rect::new(5, 6, 64, 64)));
        assert_eq!(s.game_tile, Some(GameTile { rel_x: 16, rel_y: 200 }));
        assert_eq!(s.shop_side, "right");
        assert!(s.collapsed);
        assert!(s.no_activate);
        // v3 기본값
        assert_eq!(s.tile_opacity, DEFAULT_TILE_OPACITY);
        assert_eq!(s.bookmark_tab, TAB_TODO);
        assert!(!s.bookmark_migrated);
        assert_eq!(s.alarm, AlarmSettings::default());
        assert!(s.power_profile.is_none());
    }

    #[test]
    fn tile_opacity_is_clamped() {
        assert_eq!(clamp_tile_opacity(5.0), MAX_TILE_OPACITY);
        assert_eq!(clamp_tile_opacity(0.0), MIN_TILE_OPACITY);
        assert_eq!(clamp_tile_opacity(f64::NAN), DEFAULT_TILE_OPACITY);
        assert_eq!(clamp_tile_opacity(0.5), 0.5);
    }

    #[test]
    fn alarm_defaults_are_enabled() {
        let a = AlarmSettings::default();
        assert!(a.master);
        assert!(a.popup);
        assert!(a.voice);
        assert_eq!(a.leads, vec![0, 5]);
        assert!(a.content_on("fieldboss"));
    }

    #[test]
    fn alarm_normalize_sanitizes_leads_and_volume() {
        let a = AlarmSettings {
            leads: vec![7, 5, 5, 0, 99, 3],
            volume: 3.0,
            voice_name: "bogus".into(),
            ..AlarmSettings::default()
        }
        .normalized();
        assert_eq!(a.leads, vec![0, 3, 5]);
        assert_eq!(a.volume, 1.0);
        assert_eq!(a.voice_name, "ruri");
        let g = AlarmSettings { voice_name: "geonwoo".into(), ..AlarmSettings::default() }.normalized();
        assert_eq!(g.voice_name, "geonwoo");
    }

    // 이행 입력용 규칙 정의(id, content). 실제 embedded 표와 같은 다섯 줄.
    fn rule_defs() -> Vec<(String, String)> {
        vec![
            ("fieldboss_sangun".into(), "fieldboss".into()),
            ("fieldboss_haegol".into(), "fieldboss".into()),
            ("nakhwa_boss".into(), "nakhwa".into()),
            ("nakhwa_lord".into(), "nakhwa".into()),
            ("dimension".into(), "dimension".into()),
        ]
    }

    #[test]
    fn migrate_default_gives_all_rows_start_and_five() {
        // 새 설치: 기본값(모든 콘텐츠 켜짐·leads=[0,5]) → 모든 줄이 [0,5].
        let mut a = AlarmSettings::default();
        a.migrate_rules(&rule_defs());
        let m = a.rules.unwrap();
        assert_eq!(m.len(), 5);
        for id in ["fieldboss_sangun", "fieldboss_haegol", "nakhwa_boss", "nakhwa_lord", "dimension"] {
            assert_eq!(m.get(id).unwrap(), &vec![0, 5], "{id}");
        }
    }

    #[test]
    fn migrate_content_off_makes_its_rows_empty() {
        // 옛 설정: 필드보스 꺼짐, leads=[5]. 필드보스 두 줄은 빈 목록, 나머지는 [5].
        let mut contents = HashMap::new();
        contents.insert("fieldboss".to_string(), false);
        let mut a = AlarmSettings { contents, leads: vec![5], ..AlarmSettings::default() };
        a.migrate_rules(&rule_defs());
        let m = a.rules.unwrap();
        assert!(m.get("fieldboss_sangun").unwrap().is_empty());
        assert!(m.get("fieldboss_haegol").unwrap().is_empty());
        assert_eq!(m.get("nakhwa_boss").unwrap(), &vec![5]);
        assert_eq!(m.get("dimension").unwrap(), &vec![5]);
    }

    #[test]
    fn migrate_preserves_multiple_leads_and_runs_once() {
        // 여러 시점(1·5·10), 모두 켜짐 → 모든 줄이 정렬된 [1,5,10].
        let mut a = AlarmSettings { leads: vec![10, 1, 5], ..AlarmSettings::default() };
        a.migrate_rules(&rule_defs());
        let m = a.rules.clone().unwrap();
        assert_eq!(m.get("nakhwa_lord").unwrap(), &vec![1, 5, 10]);
        // 이미 이행됨(Some) → 두 번째 호출은 바꾸지 않는다.
        a.leads = vec![0];
        a.migrate_rules(&rule_defs());
        assert_eq!(a.rules.unwrap().get("nakhwa_lord").unwrap(), &vec![1, 5, 10]);
    }

    #[test]
    fn alarm_content_toggle_round_trips() {
        let p = tmp("alarm_rt");
        let mut contents = HashMap::new();
        contents.insert("fieldboss".to_string(), false);
        let s = Settings {
            alarm: AlarmSettings { contents, ..AlarmSettings::default() },
            power_profile: Some(serde_json::json!({"atk": 1234})),
            bookmark_tab: TAB_POWER.to_string(),
            tile_opacity: 0.4,
            ..Settings::default()
        };
        save(&p, &s).unwrap();
        let got = load(&p);
        assert!(!got.alarm.content_on("fieldboss"));
        assert!(got.alarm.content_on("nakhwa"));
        assert_eq!(got.bookmark_tab, TAB_POWER);
        assert_eq!(got.tile_opacity, 0.4);
        assert_eq!(got.power_profile, Some(serde_json::json!({"atk": 1234})));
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

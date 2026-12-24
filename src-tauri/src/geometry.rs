
use serde::{Deserialize, Serialize};

const MIN_VISIBLE_W: i32 = 80;
const MIN_VISIBLE_H: i32 = 40;

const MIN_W: i32 = 220;
const MIN_H: i32 = 320;
const DEFAULT_W: i32 = 300;
const HEIGHT_MARGIN: i32 = 48;

/// 새 설치 기본 펼친 창 크기(논리 px). 사용자 초기 세팅값 261x418.
/// 작업영역보다 높으면 `default_main_height_phys` 가 영역 안으로 줄인다.
pub const DEFAULT_MAIN_W: i32 = 261;
pub const DEFAULT_MAIN_H: i32 = 418;

/// 기본 높이를 물리 px 로. 작업영역을 넘으면 그 안으로 줄여 화면 밖으로 안 나가게 한다.
pub fn default_main_height_phys(work_area_h_phys: i32, scale: f64) -> i32 {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let desired = (DEFAULT_MAIN_H as f64 * scale).round() as i32;
    let floor = ((MIN_H as f64 * scale).round() as i32).min(work_area_h_phys.max(1));
    desired.min(work_area_h_phys).max(floor)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }
    fn right(&self) -> i32 {
        self.x + self.w
    }
    fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

fn overlap_w(a: &Rect, b: &Rect) -> i32 {
    (a.right().min(b.right()) - a.x.max(b.x)).max(0)
}

fn overlap_h(a: &Rect, b: &Rect) -> i32 {
    (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0)
}

fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo {
        lo
    } else {
        v.max(lo).min(hi)
    }
}

pub fn is_visible_enough(rect: &Rect, monitors: &[Rect]) -> bool {
    monitors.iter().any(|m| {
        overlap_w(rect, m) >= MIN_VISIBLE_W.min(rect.w)
            && overlap_h(rect, m) >= MIN_VISIBLE_H.min(rect.h)
    })
}

pub fn correct_bounds(mut rect: Rect, monitors: &[Rect], primary: usize) -> Rect {
    if monitors.is_empty() {
        return rect;
    }
    let m = monitors.get(primary).unwrap_or(&monitors[0]);
    if rect.w < MIN_W || rect.h < MIN_H {
        rect.w = DEFAULT_W.min(m.w);
        rect.h = (m.h - HEIGHT_MARGIN).clamp(MIN_H.min(m.h), m.h);
    }
    if is_visible_enough(&rect, monitors) {
        return rect;
    }
    let w = rect.w.min(m.w);
    let h = rect.h.min(m.h);
    let x = clamp(rect.x, m.x, m.x + m.w - w);
    let y = clamp(rect.y, m.y, m.y + m.h - h);
    Rect { x, y, w, h }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

fn overlap_area(a: &Rect, b: &Rect) -> i64 {
    overlap_w(a, b) as i64 * overlap_h(a, b) as i64
}

pub fn host_area(main: &Rect, areas: &[Rect], primary: usize) -> Rect {
    let best = areas
        .iter()
        .copied()
        .filter(|a| overlap_area(main, a) > 0)
        .max_by_key(|a| overlap_area(main, a));
    best.unwrap_or_else(|| *areas.get(primary).unwrap_or(&areas[0]))
}

pub fn shop_bounds(main: Rect, areas: &[Rect], primary: usize, side: Side, shop_w: i32, gap: i32) -> Rect {
    let area = if areas.is_empty() {
        Rect::new(main.x - shop_w - gap, main.y, main.w + 2 * (shop_w + gap), main.h)
    } else {
        host_area(&main, areas, primary)
    };
    let w = shop_w.max(1).min(area.w.max(1));
    let h = main.h.min(area.h).max(1);
    let y = clamp(main.y, area.y, (area.y + area.h - h).max(area.y));

    let left_x = main.x - gap - w;
    let right_x = main.right() + gap;
    let fits = |x: i32| x >= area.x && x + w <= area.x + area.w;
    let (first, second) = match side {
        Side::Left => (left_x, right_x),
        Side::Right => (right_x, left_x),
    };
    let x = if fits(first) {
        first
    } else if fits(second) {
        second
    } else {
        clamp(first, area.x, (area.x + area.w - w).max(area.x))
    };
    Rect::new(x, y, w, h)
}

fn center_x(r: &Rect) -> i32 {
    r.x + r.w / 2
}

pub fn box_bounds(
    shop: Rect,
    overlay: Rect,
    areas: &[Rect],
    primary: usize,
    box_w: i32,
    box_h: i32,
    gap: i32,
) -> Rect {
    let area = if areas.is_empty() {
        Rect::new(
            shop.x - box_w - gap,
            shop.y,
            shop.w + overlay.w + 2 * (box_w + gap),
            shop.h.max(box_h),
        )
    } else {
        host_area(&shop, areas, primary)
    };
    let w = box_w.max(1).min(area.w.max(1));
    let h = box_h.max(1).min(shop.h.max(1));
    let y = shop.y;

    let outer_left = center_x(&shop) < center_x(&overlay);
    let outer_x = if outer_left { shop.x - gap - w } else { shop.right() + gap };
    let beyond_x = if outer_left { overlay.right() + gap } else { overlay.x - gap - w };

    let fits = |x: i32| x >= area.x && x + w <= area.x + area.w;
    let clear_shop = |x: i32| x + w <= shop.x || x >= shop.right();

    let x = if fits(outer_x) {
        outer_x
    } else if fits(beyond_x) && clear_shop(beyond_x) {
        beyond_x
    } else {
        let left_room = shop.x - area.x;
        let right_room = area.x + area.w - shop.right();
        if left_room >= w && left_room >= right_room {
            shop.x - gap - w
        } else if right_room >= w {
            shop.right() + gap
        } else if left_room >= right_room {
            area.x
        } else {
            area.x + area.w - w
        }
    };
    let x = clamp(x, area.x, (area.x + area.w - w).max(area.x));
    Rect::new(x, y, w, h)
}

pub fn tile_rect(work: Rect, scale: f64, size: f64, margin: f64) -> Rect {
    let s = (size * scale).round() as i32;
    let m = (margin * scale).round() as i32;
    Rect::new(work.right() - s - m, work.bottom() - s - m, s, s)
}

/// 아이콘이 게임 창 밖으로 안 나가게 상대 위치(게임 좌상단 기준)를 창 안으로 clamp.
pub fn clamp_rel(game_w: i32, game_h: i32, tile_w: i32, tile_h: i32, rel_x: i32, rel_y: i32) -> (i32, i32) {
    ((rel_x).clamp(0, (game_w - tile_w).max(0)), (rel_y).clamp(0, (game_h - tile_h).max(0)))
}

/// 접힌 아이콘(작은 창)을 화면 안으로만 당긴다. 크기는 그대로 두고(리셋 없음) 위치만 clamp.
/// 이미 충분히 보이면 그대로 둔다.
pub fn clamp_tile_to_monitors(tile: Rect, monitors: &[Rect], primary: usize) -> Rect {
    if monitors.is_empty() || is_visible_enough(&tile, monitors) {
        return tile;
    }
    let m = monitors.get(primary).unwrap_or(&monitors[0]);
    let w = tile.w.min(m.w);
    let h = tile.h.min(m.h);
    let x = clamp(tile.x, m.x, m.x + m.w - w);
    let y = clamp(tile.y, m.y, m.y + m.h - h);
    Rect::new(x, y, w, h)
}

/// 저장값이 없을 때 기본 위치: 게임 창 왼쪽 끝에서 margin 만큼 안쪽, 세로 가운데.
pub fn default_rel_left_center(game_w: i32, game_h: i32, tile_w: i32, tile_h: i32, margin: i32) -> (i32, i32) {
    clamp_rel(game_w, game_h, tile_w, tile_h, margin, (game_h - tile_h) / 2)
}

/// 접힌 아이콘을 영역의 왼쪽(안쪽 margin)·세로 가운데에 놓는다(절대 위치, 게임 밖 방식 초기화용).
pub fn tile_left_center(area: Rect, size: i32, margin: i32) -> Rect {
    let size = size.max(1);
    let x = area.x + margin;
    let y = area.y + ((area.h - size) / 2).max(0);
    Rect::new(x, y, size, size)
}

/// 게임 rect + 상대 위치 → 아이콘의 절대 위치(물리 px, 창 안으로 clamp).
pub fn tile_follow(game: Rect, tile_w: i32, tile_h: i32, rel_x: i32, rel_y: i32) -> Rect {
    let (rx, ry) = clamp_rel(game.w, game.h, tile_w, tile_h, rel_x, rel_y);
    Rect::new(game.x + rx, game.y + ry, tile_w, tile_h)
}

/// 펼친 창을 게임 클라이언트 좌상단 기준 상대 오프셋만큼 둔다(크기 유지, 클램프 없음).
pub fn expand_follow(game: Rect, rel_x: i32, rel_y: i32, w: i32, h: i32) -> Rect {
    Rect::new(game.x + rel_x, game.y + rel_y, w, h)
}

/// 두 사각형이 실제로 겹치는지(가로·세로 모두 겹침 > 0).
pub fn rects_overlap(a: &Rect, b: &Rect) -> bool {
    overlap_w(a, b) > 0 && overlap_h(a, b) > 0
}

/// 게임이 떠 있을 때(Visible) 오버레이를 보일지 결정한다.
/// - 포그라운드가 게임이거나 우리 자신이면 보인다.
/// - 다른 창이 앞이면, 그 창이 게임 클라이언트 영역과 겹칠 때만 숨긴다
///   (다른 모니터나 게임과 안 겹치는 창을 클릭하면 계속 보인다).
/// - fg_rect 가 None(최소화·숨김·작업표시줄/바탕화면 등 제외 대상)이면 숨기지 않는다.
///
/// 게임을 못 찾거나 최소화면 이 함수를 쓰지 않는다(호출자에서 처리).
pub fn visible_over_game(
    fg_pid: Option<u32>,
    fg_rect: Option<Rect>,
    game: Rect,
    game_pid: u32,
    self_pid: u32,
) -> bool {
    if matches!(fg_pid, Some(p) if p == game_pid || p == self_pid) {
        return true;
    }
    match fg_rect {
        Some(r) => !rects_overlap(&r, &game),
        None => true,
    }
}

/// 트레이에서 막 복귀한 직후(force)에는 포그라운드와 상관없이 보이게 하고,
/// 게임이 한 번 맨 앞으로 오면(자연 표시) 유예를 풀어 이후엔 일반 규칙을 따른다.
/// `natural` = `visible_over_game(...)`. 반환: (표시할지, 새 force 값).
pub fn visible_with_force(natural: bool, force: bool) -> (bool, bool) {
    (natural || force, force && !natural)
}

/// 펼친 창을 아이콘 자리에서 오른쪽 아래로 펼친다: 좌상단을 아이콘 좌상단에 맞추고,
/// 영역(게임 클라이언트 또는 작업영역) 밖으로 넘칠 때만 넘친 만큼만 안으로 민다.
pub fn expand_bounds(icon: Rect, w: i32, h: i32, area: Rect) -> Rect {
    let w = w.max(1);
    let h = h.max(1);
    let mut x = icon.x;
    let mut y = icon.y;
    if x + w > area.x + area.w {
        x = area.x + area.w - w;
    }
    if x < area.x {
        x = area.x;
    }
    if y + h > area.y + area.h {
        y = area.y + area.h - h;
    }
    if y < area.y {
        y = area.y;
    }
    Rect::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_sits_at_bottom_right_of_work_area() {
        assert_eq!(tile_rect(Rect::new(0, 0, 2560, 1400), 1.0, 64.0, 16.0), Rect::new(2480, 1320, 64, 64));
        assert_eq!(tile_rect(Rect::new(-1080, -480, 1080, 1880), 1.5, 64.0, 16.0), Rect::new(-120, 1280, 96, 96));
    }

    fn fhd() -> Vec<Rect> {
        vec![Rect::new(0, 0, 1920, 1040)]
    }

    #[test]
    fn inside_is_kept() {
        let r = Rect::new(0, 0, 300, 720);
        assert_eq!(correct_bounds(r, &fhd(), 0), r);
    }

    #[test]
    fn fully_right_offscreen_moves_in() {
        let r = Rect::new(5000, 100, 300, 720);
        let got = correct_bounds(r, &fhd(), 0);
        assert!(is_visible_enough(&got, &fhd()));
        assert_eq!(got.w, 300);
        assert_eq!(got.x + got.w, 1920);
    }

    #[test]
    fn negative_offscreen_moves_in() {
        let r = Rect::new(-500, -500, 300, 720);
        let got = correct_bounds(r, &fhd(), 0);
        assert!(is_visible_enough(&got, &fhd()));
        assert_eq!(got.x, 0);
        assert_eq!(got.y, 0);
    }

    #[test]
    fn slightly_off_left_is_kept() {
        let r = Rect::new(-100, 50, 300, 720);
        assert_eq!(correct_bounds(r, &fhd(), 0), r);
    }

    #[test]
    fn oversized_but_overlapping_is_kept() {
        let r = Rect::new(-100, -100, 3000, 3000);
        assert_eq!(correct_bounds(r, &fhd(), 0), r);
    }

    #[test]
    fn oversized_and_offscreen_shrinks_to_fit() {
        let r = Rect::new(5000, 5000, 3000, 3000);
        let got = correct_bounds(r, &fhd(), 0);
        assert_eq!(got.w, 1920);
        assert_eq!(got.h, 1040);
        assert_eq!(got.x, 0);
        assert_eq!(got.y, 0);
        assert!(is_visible_enough(&got, &fhd()));
    }

    #[test]
    fn second_monitor_overlap_is_kept() {
        let monitors = vec![Rect::new(0, 0, 1920, 1040), Rect::new(1920, 0, 2560, 1440)];
        let r = Rect::new(2000, 100, 300, 720);
        assert_eq!(correct_bounds(r, &monitors, 0), r);
    }

    #[test]
    fn removed_second_monitor_pulls_window_back() {
        let r = Rect::new(2500, 100, 300, 720);
        let got = correct_bounds(r, &fhd(), 0);
        assert!(is_visible_enough(&got, &fhd()));
    }

    #[test]
    fn no_monitors_returns_unchanged() {
        let r = Rect::new(2500, 100, 300, 720);
        assert_eq!(correct_bounds(r, &[], 0), r);
    }

    #[test]
    fn tiny_saved_size_is_reset_to_default() {
        let r = Rect::new(100, 100, 16, 16);
        let got = correct_bounds(r, &fhd(), 0);
        assert_eq!(got.w, 300);
        assert_eq!(got.h, 1040 - 48);
        assert!(is_visible_enough(&got, &fhd()));
    }

    #[test]
    fn tiny_and_offscreen_is_reset_and_pulled_in() {
        let r = Rect::new(5000, 5000, 16, 16);
        let got = correct_bounds(r, &fhd(), 0);
        assert_eq!(got.w, 300);
        assert_eq!(got.h, 1040 - 48);
        assert!(is_visible_enough(&got, &fhd()));
    }

    #[test]
    fn narrow_width_alone_triggers_reset() {
        let r = Rect::new(100, 100, 200, 720);
        let got = correct_bounds(r, &fhd(), 0);
        assert_eq!(got.w, 300);
        assert_eq!(got.h, 1040 - 48);
    }

    #[test]
    fn short_height_alone_triggers_reset() {
        let r = Rect::new(100, 100, 300, 200);
        let got = correct_bounds(r, &fhd(), 0);
        assert_eq!(got.w, 300);
        assert_eq!(got.h, 1040 - 48);
    }

    #[test]
    fn at_minimum_size_is_kept() {
        let r = Rect::new(100, 100, 220, 320);
        assert_eq!(correct_bounds(r, &fhd(), 0), r);
    }

    #[test]
    fn shop_left_when_room() {
        let main = Rect::new(800, 100, 300, 700);
        let got = shop_bounds(main, &fhd(), 0, Side::Left, 320, 8);
        assert_eq!(got.x, 800 - 8 - 320);
        assert_eq!(got.w, 320);
        assert_eq!(got.y, 100);
        assert_eq!(got.h, 700);
    }

    #[test]
    fn shop_right_when_room() {
        let main = Rect::new(800, 100, 300, 700);
        let got = shop_bounds(main, &fhd(), 0, Side::Right, 320, 8);
        assert_eq!(got.x, 1100 + 8);
        assert_eq!(got.w, 320);
    }

    #[test]
    fn shop_flips_to_right_when_left_no_room() {
        let main = Rect::new(0, 100, 300, 700);
        let got = shop_bounds(main, &fhd(), 0, Side::Left, 320, 8);
        assert_eq!(got.x, 300 + 8);
        assert!(got.x + got.w <= 1920);
    }

    #[test]
    fn shop_flips_to_left_when_right_no_room() {
        let main = Rect::new(1620, 100, 300, 700);
        let got = shop_bounds(main, &fhd(), 0, Side::Right, 320, 8);
        assert_eq!(got.x, 1620 - 8 - 320);
        assert!(got.x >= 0);
    }

    #[test]
    fn shop_pushed_in_when_neither_side_fits() {
        let main = Rect::new(60, 100, 1800, 700);
        let got = shop_bounds(main, &fhd(), 0, Side::Left, 320, 8);
        assert!(got.x >= 0);
        assert!(got.x + got.w <= 1920);
        assert_eq!(got.w, 320);
    }

    #[test]
    fn shop_height_capped_to_overlay_and_clamped_into_area() {
        let main = Rect::new(800, 900, 300, 1000);
        let got = shop_bounds(main, &fhd(), 0, Side::Left, 320, 8);
        assert_eq!(got.h, 1000);
        assert_eq!(got.y, 40);
        assert!(got.y + got.h <= 1040);
    }

    #[test]
    fn shop_overlay_taller_than_area_shrinks_to_area() {
        let main = Rect::new(800, 0, 300, 1200);
        let got = shop_bounds(main, &fhd(), 0, Side::Left, 320, 8);
        assert_eq!(got.h, 1040);
        assert_eq!(got.y, 0);
    }

    #[test]
    fn shop_follows_to_second_monitor() {
        let areas = vec![Rect::new(0, 0, 1920, 1040), Rect::new(1920, 0, 2560, 1400)];
        let main = Rect::new(2600, 100, 300, 700);
        let got = shop_bounds(main, &areas, 0, Side::Left, 320, 8);
        assert_eq!(got.x, 2600 - 8 - 320);
        assert!(got.x >= 1920);
    }

    #[test]
    fn shop_width_respects_scale_via_caller() {
        let main = Rect::new(900, 100, 300, 700);
        let got = shop_bounds(main, &fhd(), 0, Side::Left, 480, 12);
        assert_eq!(got.w, 480);
        assert_eq!(got.x, 900 - 12 - 480);
    }

    #[test]
    fn box_outer_left_when_shop_is_left() {
        let overlay = Rect::new(900, 100, 300, 700);
        let shop = Rect::new(580, 100, 320, 700);
        let got = box_bounds(shop, overlay, &fhd(), 0, 300, 360, 8);
        assert_eq!(got.x + got.w, 580 - 8);
        assert!(got.x + got.w <= shop.x);
        assert_eq!(got.y, shop.y);
    }

    #[test]
    fn box_outer_right_when_shop_is_right() {
        let overlay = Rect::new(300, 100, 300, 700);
        let shop = Rect::new(608, 100, 320, 700);
        let got = box_bounds(shop, overlay, &fhd(), 0, 300, 360, 8);
        assert_eq!(got.x, shop.right() + 8);
        assert!(got.x >= shop.right());
    }

    #[test]
    fn box_flips_beyond_overlay_when_outer_full() {
        let overlay = Rect::new(330, 100, 300, 700);
        let shop = Rect::new(10, 100, 320, 700);
        let got = box_bounds(shop, overlay, &fhd(), 0, 300, 360, 8);
        assert_eq!(got.x, overlay.right() + 8);
        assert!(got.x >= shop.right());
    }

    #[test]
    fn box_top_equals_shop_and_fits_short_content() {
        let overlay = Rect::new(900, 100, 300, 700);
        let shop = Rect::new(580, 100, 320, 700);
        let got = box_bounds(shop, overlay, &fhd(), 0, 300, 180, 8);
        assert_eq!(got.y, shop.y);
        assert_eq!(got.h, 180);
        assert!(got.y + got.h <= shop.y + shop.h);
    }

    #[test]
    fn box_height_capped_to_shop_when_content_long() {
        let overlay = Rect::new(900, 100, 300, 700);
        let shop = Rect::new(580, 100, 320, 700);
        let got = box_bounds(shop, overlay, &fhd(), 0, 300, 2000, 8);
        assert_eq!(got.y, shop.y);
        assert_eq!(got.h, shop.h);
        assert_eq!(got.y + got.h, shop.y + shop.h);
    }

    #[test]
    fn box_avoids_covering_shop_when_tight() {
        let overlay = Rect::new(1600, 100, 300, 700);
        let shop = Rect::new(40, 100, 1540, 700);
        let got = box_bounds(shop, overlay, &fhd(), 0, 300, 360, 8);
        assert_eq!(got.x, shop.right() + 8);
        assert!(got.x + got.w <= 1920);
    }

    #[test]
    fn shop_no_areas_falls_back_to_main() {
        let main = Rect::new(800, 100, 300, 700);
        let got = shop_bounds(main, &[], 0, Side::Left, 320, 8);
        assert_eq!(got.w, 320);
        assert_eq!(got.h, 700);
        assert_eq!(got.x, 800 - 8 - 320);
    }

    #[test]
    fn default_height_fits_work_area_at_100_125() {
        assert_eq!(default_main_height_phys(1040, 1.0), DEFAULT_MAIN_H);
        assert_eq!(
            default_main_height_phys(1040, 1.25),
            (DEFAULT_MAIN_H as f64 * 1.25f64).round() as i32
        );
        assert!(default_main_height_phys(1040, 1.25) <= 1040);
    }

    #[test]
    fn default_height_clamps_when_work_area_shorter() {
        // 작업영역이 기본 높이보다 낮으면 그 안으로 줄인다.
        assert_eq!(default_main_height_phys(300, 1.0), 300);
        // 영역이 넉넉하면 기본 높이 그대로(418 < 1040).
        assert_eq!(default_main_height_phys(1040, 1.0), DEFAULT_MAIN_H);
    }

    #[test]
    fn rel_is_clamped_inside_game() {
        assert_eq!(clamp_rel(800, 600, 64, 64, 100, 100), (100, 100));
        assert_eq!(clamp_rel(800, 600, 64, 64, -20, -20), (0, 0));
        assert_eq!(clamp_rel(800, 600, 64, 64, 9000, 9000), (736, 536));
    }

    #[test]
    fn rel_clamps_to_zero_when_tile_bigger_than_game() {
        assert_eq!(clamp_rel(40, 40, 64, 64, 10, 10), (0, 0));
    }

    #[test]
    fn follow_adds_offset_and_clamps_on_shrink() {
        let big = Rect::new(100, 200, 800, 600);
        assert_eq!(tile_follow(big, 64, 64, 300, 300), Rect::new(400, 500, 64, 64));
        // 창이 줄어 상대 위치가 밖이면 안쪽으로 당긴다(절대 위치만 clamp, rel 은 보존).
        let small = Rect::new(100, 200, 200, 150);
        assert_eq!(tile_follow(small, 64, 64, 300, 300), Rect::new(236, 286, 64, 64));
    }

    #[test]
    fn expand_follow_keeps_offset_without_clamp() {
        let g = Rect::new(100, 200, 800, 600);
        assert_eq!(expand_follow(g, 30, 40, 274, 812), Rect::new(130, 240, 274, 812));
        // 게임이 음수 좌표(다른 모니터 등)로 가도 오프셋 그대로, 클램프하지 않는다.
        let g2 = Rect::new(-500, -300, 800, 600);
        assert_eq!(expand_follow(g2, 30, 40, 274, 812), Rect::new(-470, -260, 274, 812));
        // 음수 오프셋(창이 게임 왼쪽/위)도 그대로.
        assert_eq!(expand_follow(g, -50, -20, 274, 812), Rect::new(50, 180, 274, 812));
    }

    #[test]
    fn tile_onscreen_kept_when_visible() {
        let t = Rect::new(100, 100, 64, 64);
        assert_eq!(clamp_tile_to_monitors(t, &fhd(), 0), t);
    }

    #[test]
    fn tile_offscreen_pulled_in_without_resize() {
        let t = Rect::new(5000, 5000, 64, 64);
        let got = clamp_tile_to_monitors(t, &fhd(), 0);
        assert_eq!(got.w, 64);
        assert_eq!(got.h, 64);
        assert_eq!(got.x + got.w, 1920);
        assert_eq!(got.y + got.h, 1040);
    }

    #[test]
    fn default_rel_left_center_sits_left_and_mid() {
        // 800x600 게임, 64 아이콘, margin 16 → 왼쪽 16, 세로 가운데 (600-64)/2=268
        assert_eq!(default_rel_left_center(800, 600, 64, 64, 16), (16, 268));
        // 작은 창이면 0 으로 눌러붙는다.
        assert_eq!(default_rel_left_center(60, 60, 64, 64, 16), (0, 0));
    }

    #[test]
    fn tile_left_center_in_area() {
        let a = Rect::new(100, 200, 800, 600);
        assert_eq!(tile_left_center(a, 64, 16), Rect::new(116, 200 + (600 - 64) / 2, 64, 64));
    }

    #[test]
    fn force_show_keeps_visible_until_game_front() {
        // 복귀 직후 포그라운드가 게임이 아니어도(natural=false) 보이고 force 유지.
        assert_eq!(visible_with_force(false, true), (true, true));
        // 게임이 맨 앞으로 오면 보이고 force 해제.
        assert_eq!(visible_with_force(true, true), (true, false));
        // force 없으면 일반 규칙: natural 그대로.
        assert_eq!(visible_with_force(true, false), (true, false));
        assert_eq!(visible_with_force(false, false), (false, false));
    }

    #[test]
    fn rects_overlap_basic() {
        let g = Rect::new(100, 100, 400, 300);
        assert!(rects_overlap(&Rect::new(200, 200, 100, 100), &g));
        // 가장자리만 닿으면(겹침 0) 안 겹친 것으로 본다.
        assert!(!rects_overlap(&Rect::new(500, 100, 100, 100), &g));
        // 완전히 떨어진 창(다른 모니터 등).
        assert!(!rects_overlap(&Rect::new(2000, 100, 300, 300), &g));
    }

    #[test]
    fn visible_over_game_rule() {
        let game = Rect::new(255, 284, 1292, 727);
        // 게임/우리 자신이 앞이면 항상 보인다(겹쳐도).
        assert!(visible_over_game(Some(10), Some(game), game, 10, 20));
        assert!(visible_over_game(Some(20), Some(game), game, 10, 20));
        // 다른 창이 앞이고 게임과 겹치면 숨긴다.
        let over = Rect::new(400, 400, 500, 300);
        assert!(!visible_over_game(Some(99), Some(over), game, 10, 20));
        // 다른 창이지만 게임과 안 겹치면(다른 모니터 등) 계속 보인다.
        let away = Rect::new(2000, 100, 400, 300);
        assert!(visible_over_game(Some(99), Some(away), game, 10, 20));
        // 작업표시줄/바탕화면/최소화 등 제외 대상(rect=None)이면 숨기지 않는다.
        assert!(visible_over_game(Some(99), None, game, 10, 20));
        assert!(visible_over_game(None, None, game, 10, 20));
    }

    #[test]
    fn expand_aligns_top_left_to_icon_when_room() {
        let area = Rect::new(0, 0, 1920, 1040);
        // 아이콘 좌상단에 맞추고(넘치지 않으면 그대로).
        let icon = Rect::new(400, 120, 274, 64);
        assert_eq!(expand_bounds(icon, 274, 812, area), Rect::new(400, 120, 274, 812));
    }

    #[test]
    fn expand_pushes_up_when_bottom_overflows() {
        let area = Rect::new(0, 0, 1920, 1040);
        // 아래로 펼치면 넘칠 때만, 넘친 만큼만 위로 민다.
        let icon = Rect::new(400, 300, 64, 64);
        assert_eq!(expand_bounds(icon, 274, 812, area), Rect::new(400, 1040 - 812, 274, 812));
    }

    #[test]
    fn expand_pushes_in_only_overflow() {
        let area = Rect::new(0, 0, 1920, 1040);
        // 아이콘이 오른쪽 아래 구석: 넘친 만큼만 왼쪽 위로 민다.
        let icon = Rect::new(1840, 960, 64, 64);
        assert_eq!(expand_bounds(icon, 274, 812, area), Rect::new(1920 - 274, 1040 - 812, 274, 812));
    }

    #[test]
    fn expand_within_game_area_offset() {
        // 게임 클라이언트 영역이 화면 일부일 때도 그 영역 기준으로 민다.
        let area = Rect::new(500, 200, 800, 600);
        let icon = Rect::new(1200, 700, 64, 64);
        let got = expand_bounds(icon, 300, 400, area);
        assert_eq!(got, Rect::new(500 + 800 - 300, 200 + 600 - 400, 300, 400));
    }

    #[test]
    fn expand_clamps_to_origin_when_bigger_than_area() {
        let area = Rect::new(100, 100, 200, 150);
        let icon = Rect::new(260, 230, 64, 64);
        // 창이 영역보다 크면 좌상단을 영역 원점에 맞춘다.
        assert_eq!(expand_bounds(icon, 400, 300, area), Rect::new(100, 100, 400, 300));
    }
}

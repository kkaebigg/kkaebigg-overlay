
use serde::{Deserialize, Serialize};

const MIN_VISIBLE_W: i32 = 80;
const MIN_VISIBLE_H: i32 = 40;

const MIN_W: i32 = 220;
const MIN_H: i32 = 320;
const DEFAULT_W: i32 = 300;
const HEIGHT_MARGIN: i32 = 48;

/// 새 설치 기본 크기(논리 px). 높이 812 = 매일 탭 13줄(마지막 「흑전 상점」)이 스크롤 없이 보이는 값.
pub const DEFAULT_MAIN_W: i32 = 274;
pub const DEFAULT_MAIN_H: i32 = 812;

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

fn host_area(main: &Rect, areas: &[Rect], primary: usize) -> Rect {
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
    fn default_height_fits_1080p_at_100_125() {
        assert_eq!(default_main_height_phys(1040, 1.0), 812);
        assert_eq!(default_main_height_phys(1040, 1.25), (812.0 * 1.25f64).round() as i32);
        assert!(default_main_height_phys(1040, 1.25) <= 1040);
    }

    #[test]
    fn default_height_clamps_when_too_tall() {
        assert_eq!(default_main_height_phys(1040, 1.5), 1040);
        assert_eq!(default_main_height_phys(728, 1.0), 728);
    }
}

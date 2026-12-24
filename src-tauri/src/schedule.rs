
use std::sync::atomic::{AtomicI64, Ordering};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};

const KST_OFFSET_SECS: i32 = 9 * 3600;
const BIWEEKLY_SECS: i64 = 14 * 24 * 3600;

/// 서버 시간 − PC 시계(ms). `timesync` 가 측정해 넣고, `now_kst()` 가 적용한다.
/// 양수면 PC 시계가 느린 것이라 그만큼 앞당긴다. 측정 전·실패 시 0 = PC 시계 그대로.
static OFFSET_MS: AtomicI64 = AtomicI64::new(0);

pub fn offset_ms() -> i64 {
    OFFSET_MS.load(Ordering::Relaxed)
}

pub fn set_offset_ms(v: i64) {
    OFFSET_MS.store(v, Ordering::Relaxed);
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reset {
    pub hour: u32,
    pub wday: u32,
    pub biweekly_anchor: String,
}

pub fn kst() -> FixedOffset {
    FixedOffset::east_opt(KST_OFFSET_SECS).expect("KST offset is valid")
}

pub fn now_kst() -> DateTime<FixedOffset> {
    let corrected = chrono::Utc::now() + Duration::milliseconds(OFFSET_MS.load(Ordering::Relaxed));
    corrected.with_timezone(&kst())
}

fn at_kst(dt: NaiveDateTime) -> DateTime<FixedOffset> {
    // KST 는 고정 오프셋이라 모호/누락 시각이 없다.
    kst().from_local_datetime(&dt).single().expect("fixed offset has no gap")
}

pub fn daily_period_start(now: DateTime<FixedOffset>, hour: u32) -> DateTime<FixedOffset> {
    let today = now
        .date_naive()
        .and_hms_opt(hour, 0, 0)
        .expect("hour in range");
    let reset = at_kst(today);
    if now >= reset {
        reset
    } else {
        reset - Duration::days(1)
    }
}

pub fn weekly_period_start(now: DateTime<FixedOffset>, wday: u32, hour: u32) -> DateTime<FixedOffset> {
    let today_wday = now.weekday().num_days_from_monday() as i64;
    let back = (today_wday - wday as i64).rem_euclid(7);
    let reset_date = now.date_naive() - Duration::days(back);
    let reset = at_kst(reset_date.and_hms_opt(hour, 0, 0).expect("hour in range"));
    if now >= reset {
        reset
    } else {
        reset - Duration::days(7)
    }
}

pub fn biweekly_period_start(
    now: DateTime<FixedOffset>,
    anchor: &str,
) -> Option<DateTime<FixedOffset>> {
    let naive = NaiveDateTime::parse_from_str(anchor, "%Y-%m-%dT%H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(anchor, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    let anchor_dt = at_kst(naive);
    let diff = now.timestamp() - anchor_dt.timestamp();
    let k = diff.div_euclid(BIWEEKLY_SECS);
    Some(anchor_dt + Duration::seconds(k * BIWEEKLY_SECS))
}

pub fn monthly_period_start(now: DateTime<FixedOffset>, hour: u32) -> DateTime<FixedOffset> {
    let first = now
        .date_naive()
        .with_day(1)
        .expect("1일은 항상 유효")
        .and_hms_opt(hour, 0, 0)
        .expect("hour in range");
    let reset = at_kst(first);
    if now >= reset {
        return reset;
    }
    let d = now.date_naive().with_day(1).expect("1일은 항상 유효");
    let prev = if d.month() == 1 {
        chrono::NaiveDate::from_ymd_opt(d.year() - 1, 12, 1)
    } else {
        chrono::NaiveDate::from_ymd_opt(d.year(), d.month() - 1, 1)
    }
    .expect("전달 1일은 유효");
    at_kst(prev.and_hms_opt(hour, 0, 0).expect("hour in range"))
}

pub fn period_start(now: DateTime<FixedOffset>, period: &str, reset: &Reset) -> Option<i64> {
    match period {
        "daily" => Some(daily_period_start(now, reset.hour).timestamp()),
        "weekly" => Some(weekly_period_start(now, reset.wday, reset.hour).timestamp()),
        "biweekly" => biweekly_period_start(now, &reset.biweekly_anchor).map(|d| d.timestamp()),
        "monthly" => Some(monthly_period_start(now, reset.hour).timestamp()),
        _ => None,
    }
}

pub fn check_valid(
    now: DateTime<FixedOffset>,
    period: &str,
    reset: &Reset,
    stored_period_start: i64,
) -> bool {
    match period_start(now, period, reset) {
        Some(cur) => stored_period_start == cur,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(s: &str) -> DateTime<FixedOffset> {
        at_kst(NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap())
    }

    #[test]
    fn daily_after_reset_uses_today() {
        let now = dt("2026-12-20T09:00:00");
        assert_eq!(daily_period_start(now, 5), dt("2026-12-20T05:00:00"));
    }

    #[test]
    fn daily_before_reset_uses_yesterday() {
        let now = dt("2026-12-20T04:59:00");
        assert_eq!(daily_period_start(now, 5), dt("2026-12-19T05:00:00"));
    }

    #[test]
    fn daily_exactly_at_reset() {
        let now = dt("2026-12-20T05:00:00");
        assert_eq!(daily_period_start(now, 5), dt("2026-12-20T05:00:00"));
    }

    #[test]
    fn weekly_wednesday_anchor() {
        let now = dt("2026-12-20T09:00:00");
        assert_eq!(weekly_period_start(now, 2, 5), dt("2026-12-16T05:00:00"));
    }

    #[test]
    fn weekly_on_reset_day_before_hour_goes_back_a_week() {
        let now = dt("2026-12-16T04:59:00");
        assert_eq!(weekly_period_start(now, 2, 5), dt("2026-12-09T05:00:00"));
    }

    #[test]
    fn weekly_on_reset_day_after_hour_is_today() {
        let now = dt("2026-12-16T05:00:00");
        assert_eq!(weekly_period_start(now, 2, 5), dt("2026-12-16T05:00:00"));
    }

    #[test]
    fn biweekly_first_period() {
        let now = dt("2026-12-20T09:00:00");
        let got = biweekly_period_start(now, "2026-12-16T05:00").unwrap();
        assert_eq!(got, dt("2026-12-16T05:00:00"));
    }

    #[test]
    fn biweekly_second_period() {
        let now = dt("2026-12-31T00:00:00");
        let got = biweekly_period_start(now, "2026-12-16T05:00").unwrap();
        assert_eq!(got, dt("2026-12-30T05:00:00"));
    }

    #[test]
    fn biweekly_before_anchor_goes_back() {
        let now = dt("2026-12-10T00:00:00");
        let got = biweekly_period_start(now, "2026-12-16T05:00").unwrap();
        assert_eq!(got, dt("2026-12-02T05:00:00"));
    }

    #[test]
    fn biweekly_bad_anchor_is_none() {
        let now = dt("2026-12-20T09:00:00");
        assert!(biweekly_period_start(now, "not-a-date").is_none());
    }

    #[test]
    fn check_valid_resets_across_boundary() {
        let reset = Reset { hour: 5, wday: 2, biweekly_anchor: "2026-12-16T05:00".into() };
        let checked_at = daily_period_start(dt("2026-12-19T10:00:00"), 5).timestamp();
        assert!(!check_valid(dt("2026-12-20T06:00:00"), "daily", &reset, checked_at));
        assert!(check_valid(dt("2026-12-19T23:00:00"), "daily", &reset, checked_at));
    }

    #[test]
    fn period_start_unknown_period() {
        let reset = Reset { hour: 5, wday: 2, biweekly_anchor: "2026-12-16T05:00".into() };
        assert!(period_start(now_kst(), "yearly", &reset).is_none());
    }

    #[test]
    fn monthly_uses_first_of_month() {
        let now = dt("2026-12-20T09:00:00");
        assert_eq!(monthly_period_start(now, 5), dt("2026-12-01T05:00:00"));
    }

    #[test]
    fn monthly_before_first_hour_goes_to_prev_month() {
        let now = dt("2026-12-01T04:59:00");
        assert_eq!(monthly_period_start(now, 5), dt("2026-11-01T05:00:00"));
    }

    #[test]
    fn monthly_january_goes_to_previous_december() {
        let now = dt("2027-01-01T04:00:00");
        assert_eq!(monthly_period_start(now, 5), dt("2026-12-01T05:00:00"));
    }

    #[test]
    fn monthly_february_boundary() {
        let now = dt("2026-02-20T10:00:00");
        assert_eq!(monthly_period_start(now, 5), dt("2026-02-01T05:00:00"));
    }

    #[test]
    fn monthly_check_holds_across_weekly_reset() {
        let reset = Reset { hour: 5, wday: 2, biweekly_anchor: "2026-12-16T05:00".into() };
        let checked_at = monthly_period_start(dt("2026-12-05T10:00:00"), 5).timestamp();
        assert!(check_valid(dt("2026-12-23T06:00:00"), "monthly", &reset, checked_at));
        assert!(!check_valid(dt("2027-01-01T06:00:00"), "monthly", &reset, checked_at));
    }
}

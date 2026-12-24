//! 알람 카탈로그와 발화 판정(순수 로직). 시각 판정은 전용 스레드가 `schedule::now_kst()`(서버
//! 보정 적용)로 하고, 창이 숨겨져 있어도 동작한다. 같은 회차+몇 분 전은 한 번만 울리고,
//! 절전 복귀·늦은 시작으로 지난 알람을 몰아 울리지 않도록 허용 창(tolerance)을 둔다.

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::schedule;

const EMBEDDED: &str = include_str!("../default_alarms.json");

/// 알람 콘텐츠(설정에서 콘텐츠별 켜기 단위).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Content {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
struct RuleRaw {
    id: String,
    content: String,
    title: String,
    voice: String,
    days: Vec<u32>,
    time: String,
}

#[derive(Clone, Debug, Deserialize)]
struct TableRaw {
    contents: Vec<Content>,
    rules: Vec<RuleRaw>,
}

/// 발생 규칙 하나(요일·시각). id 는 규칙별 안정 식별자(설정의 시점별 켜기·음성 파일표 키).
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub content: String,
    pub title: String,
    pub voice: String,
    pub days: Vec<u32>,
    pub hour: u32,
    pub min: u32,
}

#[derive(Clone, Debug)]
pub struct AlarmTable {
    pub contents: Vec<Content>,
    pub rules: Vec<Rule>,
}

fn parse_hhmm(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once(':')?;
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
}

pub fn parse_table(raw: &str) -> Result<AlarmTable, String> {
    let t: TableRaw = serde_json::from_str(raw).map_err(|e| format!("alarms 파싱 실패: {e}"))?;
    let mut rules = Vec::with_capacity(t.rules.len());
    for r in t.rules {
        let (hour, min) = parse_hhmm(&r.time).ok_or_else(|| format!("시각 형식 오류: {}", r.time))?;
        if r.days.iter().any(|d| *d > 6) {
            return Err(format!("요일 범위 오류: {:?}", r.days));
        }
        rules.push(Rule {
            id: r.id,
            content: r.content,
            title: r.title,
            voice: r.voice,
            days: r.days,
            hour,
            min,
        });
    }
    Ok(AlarmTable { contents: t.contents, rules })
}

pub fn embedded_table() -> AlarmTable {
    parse_table(EMBEDDED).expect("번들 기본 알람표는 항상 유효")
}

/// 시험용 알람표: 두 콘텐츠를 같은 시각(매일)에 울린다. v2test 에서 환경변수로만 쓴다.
#[cfg(feature = "v2test")]
pub fn test_table_at(hour: u32, min: u32) -> AlarmTable {
    let contents = vec![
        Content { id: "fieldboss".into(), name: "필드 보스".into() },
        Content { id: "dimension".into(), name: "차원 점령전".into() },
    ];
    let days: Vec<u32> = (0..=6).collect();
    let rules = vec![
        Rule {
            id: "fieldboss_sangun".into(),
            content: "fieldboss".into(),
            title: "필드 보스 · 산군대호".into(),
            voice: "필드 보스 산군대호".into(),
            days: days.clone(),
            hour,
            min,
        },
        Rule {
            id: "dimension".into(),
            content: "dimension".into(),
            title: "차원 점령전".into(),
            voice: "차원 점령전".into(),
            days,
            hour,
            min,
        },
    ];
    AlarmTable { contents, rules }
}

/// 울려야 할 한 건(콘텐츠·제목·음성 문구·몇 분 전·발생 시각).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fire {
    pub content: String,
    pub title: String,
    pub voice: String,
    pub lead: u32,
    pub occ_ts: i64,
}

fn at_kst(date: NaiveDate, h: u32, m: u32) -> DateTime<FixedOffset> {
    let naive = date.and_hms_opt(h, m, 0).expect("시각 유효");
    schedule::kst()
        .from_local_datetime(&naive)
        .single()
        .expect("고정 오프셋엔 공백 없음")
}

/// `prev_ts`(직전 점검) 이후 `now` 까지 넘어간 발화 시점만 돌려준다.
/// 발화 시점 = 발생 시각 − (몇 분 전)*60. `(lower, now]` 안의 것만 울리며
/// `lower = max(prev_ts, now - tol_secs)` 라서, 오래 쉰 뒤 깨어나도 지난 알람을 몰아 울리지 않는다.
/// 울릴 시점은 규칙별로 정한다: `leads_for(rule_id)` 가 그 규칙에서 켜진 몇 분 전 목록.
/// 빈 목록이면 그 규칙(줄)은 울리지 않는다.
pub fn due<F: Fn(&str) -> Vec<u32>>(
    rules: &[Rule],
    now: DateTime<FixedOffset>,
    prev_ts: i64,
    tol_secs: i64,
    leads_for: F,
) -> Vec<Fire> {
    let now_ts = now.timestamp();
    let lower = prev_ts.max(now_ts - tol_secs);
    let mut out: Vec<Fire> = Vec::new();
    for rule in rules {
        let leads = leads_for(&rule.id);
        if leads.is_empty() {
            continue;
        }
        for off in -1..=1 {
            let date = now.date_naive() + Duration::days(off);
            let wd = date.weekday().num_days_from_monday();
            if !rule.days.contains(&wd) {
                continue;
            }
            let occ_ts = at_kst(date, rule.hour, rule.min).timestamp();
            for &lead in &leads {
                let fire_ts = occ_ts - (lead as i64) * 60;
                if fire_ts > lower && fire_ts <= now_ts {
                    out.push(Fire {
                        content: rule.content.clone(),
                        title: rule.title.clone(),
                        voice: rule.voice.clone(),
                        lead,
                        occ_ts,
                    });
                }
            }
        }
    }
    out.sort_by_key(|f| (f.occ_ts, f.lead));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    fn dt(s: &str) -> DateTime<FixedOffset> {
        let naive = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap();
        schedule::kst().from_local_datetime(&naive).single().unwrap()
    }

    // 모든 규칙에 같은 몇 분 전 목록을 준다.
    fn all(leads: &'static [u32]) -> impl Fn(&str) -> Vec<u32> {
        move |_| leads.to_vec()
    }

    #[test]
    fn embedded_table_shape() {
        let t = embedded_table();
        assert_eq!(t.contents.len(), 3);
        assert_eq!(t.rules.len(), 5);
        assert!(t.contents.iter().any(|c| c.id == "fieldboss"));
        // 규칙마다 안정 id 가 있고 서로 다르다(음성 파일표 키와 맞춤).
        let ids: std::collections::HashSet<_> = t.rules.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids.len(), 5);
        assert!(ids.contains("fieldboss_sangun"));
        assert!(ids.contains("dimension"));
    }

    #[test]
    fn per_rule_leads_only_that_rule_fires() {
        let t = embedded_table();
        // 낙화 보스 타임(21:10)만 시작 시각 켬, 나머지는 끔.
        let now = dt("2026-12-21T21:10:00");
        let fires = due(&t.rules, now, now.timestamp() - 1, 90, |id| {
            if id == "nakhwa_boss" { vec![0] } else { vec![] }
        });
        assert_eq!(fires.len(), 1);
        assert_eq!(fires[0].voice, "낙화의 전장 보스 타임");
    }

    #[test]
    fn all_rules_off_is_silent() {
        let t = embedded_table();
        let now = dt("2026-12-21T21:00:00");
        let fires = due(&t.rules, now, now.timestamp() - 1, 90, |_| vec![]);
        assert!(fires.is_empty());
    }

    // 2026-12-21 은 월요일, 12-22 는 화요일(schedule 테스트 기준으로 확인됨).
    #[test]
    fn start_time_fires_exactly_at_occurrence() {
        let t = embedded_table();
        // 월요일 21:00 정각, 몇 분 전=[0](시작 시각). 직전 점검은 1초 전.
        let now = dt("2026-12-21T21:00:00");
        let fires = due(&t.rules, now, now.timestamp() - 1, 90, all(&[0]));
        // 월요일: 산군대호(21:00) 시작 시각만. 낙화는 21:10/22:00 이라 아직 아님.
        assert_eq!(fires.len(), 1);
        assert_eq!(fires[0].voice, "필드 보스 산군대호");
        assert_eq!(fires[0].lead, 0);
    }

    #[test]
    fn lead_five_fires_five_minutes_before() {
        let t = embedded_table();
        let now = dt("2026-12-21T20:55:00");
        let fires = due(&t.rules, now, now.timestamp() - 1, 90, all(&[5]));
        assert_eq!(fires.len(), 1);
        assert_eq!(fires[0].voice, "필드 보스 산군대호");
        assert_eq!(fires[0].lead, 5);
    }

    #[test]
    fn same_occurrence_and_lead_fire_once_across_ticks() {
        let t = embedded_table();
        let occ = dt("2026-12-21T21:00:00").timestamp();
        // 첫 점검: 21:00 정각 → 울림.
        let now1 = dt("2026-12-21T21:00:00");
        let f1 = due(&t.rules, now1, occ - 1, 90, all(&[0]));
        assert_eq!(f1.len(), 1);
        // 다음 점검: 5초 뒤, 직전 점검=now1 → 다시 울리지 않음.
        let now2 = dt("2026-12-21T21:00:05");
        let f2 = due(&t.rules, now2, now1.timestamp(), 90, all(&[0]));
        assert!(f2.is_empty());
    }

    #[test]
    fn no_replay_after_long_sleep() {
        let t = embedded_table();
        // 절전으로 오래 쉬다 21:10 에 깨어남. 직전 점검은 20:00(한참 전).
        let now = dt("2026-12-21T21:10:30");
        let prev = dt("2026-12-21T20:00:00").timestamp();
        let fires = due(&t.rules, now, prev, 90, all(&[0, 5]));
        // 21:00 산군대호(시작/5분전)와 21:05 5분전은 허용 창(90초) 밖이라 몰아 울리지 않음.
        // 21:10 낙화 보스 타임 시작 시각만, 30초 전까지는 창 안.
        assert_eq!(fires.len(), 1);
        assert_eq!(fires[0].voice, "낙화의 전장 보스 타임");
        assert_eq!(fires[0].lead, 0);
    }

    #[test]
    fn content_off_is_silent() {
        let t = embedded_table();
        let now = dt("2026-12-21T21:00:00");
        let fires = due(&t.rules, now, now.timestamp() - 1, 90, |id: &str| if id.starts_with("fieldboss") { vec![] } else { vec![0] });
        assert!(fires.is_empty());
    }

    #[test]
    fn tuesday_haegol_and_dimension_but_not_nakhwa() {
        let t = embedded_table();
        // 화요일 21:00 → 해골장군.
        let f_boss = due(&t.rules, dt("2026-12-22T21:00:00"), dt("2026-12-22T20:59:59").timestamp(), 90, all(&[0]));
        assert_eq!(f_boss.len(), 1);
        assert_eq!(f_boss[0].voice, "필드 보스 해골장군");
        // 화요일 21:10 → 차원 점령전만(낙화는 화요일 제외).
        let f_1110 = due(&t.rules, dt("2026-12-22T21:10:00"), dt("2026-12-22T21:09:59").timestamp(), 90, all(&[0]));
        assert_eq!(f_1110.len(), 1);
        assert_eq!(f_1110[0].voice, "차원 점령전");
        // 화요일 22:00 → 낙화의 주인 없음(화요일 제외).
        let f_2200 = due(&t.rules, dt("2026-12-22T22:00:00"), dt("2026-12-22T21:59:59").timestamp(), 90, all(&[0]));
        assert!(f_2200.is_empty());
    }

    #[test]
    fn multiple_leads_can_fire_in_one_window() {
        let t = embedded_table();
        // 21:10 과 21:05 둘 다 한 점검 창 안(직전 점검 21:04:50).
        let now = dt("2026-12-21T21:10:00");
        let prev = dt("2026-12-21T21:04:50").timestamp();
        let fires = due(&t.rules, now, prev, 600, all(&[0, 5]));
        // 낙화 보스 타임 21:10 의 시작 시각(21:10)과 5분 전(21:05) 두 건.
        let nak: Vec<_> = fires.iter().filter(|f| f.content == "nakhwa").collect();
        assert_eq!(nak.len(), 2);
    }
}

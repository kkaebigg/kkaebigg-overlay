//! 서버(https://kkaebigg.com) 응답의 `Date` 헤더로 PC 시계와 서버의 시간차를 재서
//! 타이머·리셋 계산이 PC 시계가 틀려도 인게임과 같게 보이게 한다.
//!
//! 보정값은 `schedule::OFFSET_MS` 에 저장되고 `schedule::now_kst()` 가 적용한다.
//! 네트워크는 반드시 UI 스레드 밖(전용 스레드)에서만 돈다 — 이 앱은 UI 스레드
//! 블로킹 I/O 로 「응답 없음」이 났던 이력이 있어 메인 스레드에서 절대 요청하지 않는다.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter};

use crate::{schedule, updater};

/// 측정 왕복 횟수. rtt 가장 작은 표본을 채택한다.
const SAMPLES: usize = 3;
/// 재측정 주기(시작 1회 + 30분마다).
const RESYNC_SECS: u64 = 30 * 60;
/// 한 요청 제한 시간.
const TIMEOUT_SECS: u64 = 10;

fn local_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// HTTP `Date` 헤더("Sun, 06 Nov 1994 08:49:37 GMT") → unix epoch ms. 실패 시 None.
/// 헤더는 초 단위라 결과는 항상 1000의 배수(밀리초 성분 0).
pub fn parse_http_date(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(s.trim())
        .ok()
        .map(|dt| dt.timestamp_millis())
}

/// 한 번의 왕복에서 오프셋(ms) 추정.
/// - `local_before_ms` : 요청 직전 로컬 시각
/// - `server_ms`       : 응답 `Date` 헤더(ms)
/// - `local_after_ms`  : 응답 직후 로컬 시각(= 수신 시각)
///
/// 서버가 응답을 찍은 순간을 왕복의 중간으로 보고, 수신 시각의 서버 추정 시각을
/// `server_ms + rtt/2` 로 둔다. offset = (서버 추정) − (로컬 수신). 양수면 로컬이 느림.
/// `now_kst()` 는 `Utc::now() + offset` 을 쓰므로 양수 offset 이 느린 시계를 앞당긴다.
pub fn compute_offset_ms(local_before_ms: i64, server_ms: i64, local_after_ms: i64) -> i64 {
    let rtt = (local_after_ms - local_before_ms).max(0);
    server_ms + rtt / 2 - local_after_ms
}

/// 한 번 왕복해 (offset_ms, rtt_ms) 를 얻는다. 네트워크·파싱 실패 시 None.
fn measure_once() -> Option<(i64, i64)> {
    let url = updater::latest_url();
    // 정식 빌드는 https://kkaebigg.com 만 허용(updater 와 동일 정책).
    if !updater::url_allowed(&url) {
        return None;
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .build()
        .ok()?;
    let before = local_ms();
    // 본문이 필요 없으니 HEAD. 서버가 Date 헤더만 주면 된다.
    let resp = client.head(&url).send().ok()?;
    let after = local_ms();
    let date = resp.headers().get(reqwest::header::DATE)?.to_str().ok()?;
    let server_ms = parse_http_date(date)?;
    Some((compute_offset_ms(before, server_ms, after), (after - before).max(0)))
}

/// 여러 번 재서 rtt 가장 작은 표본의 offset 을 돌려준다. 전부 실패하면 None.
pub fn measure() -> Option<i64> {
    let mut best: Option<(i64, i64)> = None; // (offset, rtt)
    for _ in 0..SAMPLES {
        if let Some((off, rtt)) = measure_once() {
            match best {
                Some((_, br)) if br <= rtt => {}
                _ => best = Some((off, rtt)),
            }
        }
    }
    best.map(|(off, _)| off)
}

/// 시작 시 1회 + 30분마다 서버 시간차를 재서 전역 보정값을 갱신한다.
/// 측정에 실패하면 직전 보정값을 유지한다(최초 실패면 0 = 기존 동작).
/// 반드시 전용 스레드에서만 — UI 스레드 블로킹 금지.
pub fn start_time_sync(app: AppHandle) {
    std::thread::spawn(move || loop {
        if let Some(off) = measure() {
            schedule::set_offset_ms(off);
            // 프런트가 now()=Date.now()+offset 로 다시 계산하도록 알린다.
            let _ = app.emit("time-offset", off);
        }
        std::thread::sleep(Duration::from_secs(RESYNC_SECS));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_http_date() {
        // RFC 7231 예시(IMF-fixdate). GMT 존을 +0000 으로 읽어야 한다.
        let ms = parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap();
        assert_eq!(ms, 784111777 * 1000);
        // 초 단위라 밀리초 성분은 0.
        assert_eq!(ms % 1000, 0);
    }

    #[test]
    fn parses_with_surrounding_whitespace() {
        let ms = parse_http_date("  Wed, 21 Oct 2026 07:28:00 GMT  ").unwrap();
        assert_eq!(ms % 1000, 0);
        assert!(ms > 0);
    }

    #[test]
    fn rejects_garbage_date() {
        assert!(parse_http_date("not a date").is_none());
        assert!(parse_http_date("").is_none());
    }

    #[test]
    fn offset_zero_when_clock_matches_and_instant() {
        // 로컬=서버, rtt=0 → offset 0.
        assert_eq!(compute_offset_ms(1_000_000, 1_000_000, 1_000_000), 0);
    }

    #[test]
    fn offset_positive_when_local_is_slow() {
        // 로컬이 20초 느림, rtt=0.
        let local = 1_000_000;
        let server = local + 20_000;
        assert_eq!(compute_offset_ms(local, server, local), 20_000);
    }

    #[test]
    fn offset_negative_when_local_is_fast() {
        let local = 1_000_000;
        let server = local - 5_000;
        assert_eq!(compute_offset_ms(local, server, local), -5_000);
    }

    #[test]
    fn offset_accounts_for_half_rtt() {
        // before=0, after=200(rtt 200ms), server=1000 수신시각 기준.
        // offset = 1000 + 100 - 200 = 900.
        assert_eq!(compute_offset_ms(0, 1000, 200), 900);
    }

    #[test]
    fn offset_clamps_negative_rtt() {
        // 시계가 거꾸로 간 표본(after<before)이라도 rtt 를 0 으로 본다.
        // offset = server + 0 - after = 500 - 100 = 400.
        assert_eq!(compute_offset_ms(300, 500, 100), 400);
    }
}

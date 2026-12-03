//! 보스 키 화면에 흘릴 가짜 서버 로그. 화면 전환은 app.rs 가 맡는다.
use crate::render::format_timestamp;
use crate::rng::Rng;

const ROUTES: [(&str, &str); 8] = [
    ("GET", "/api/v1/users/{id}"),
    ("GET", "/api/v1/orders"),
    ("POST", "/api/v1/orders"),
    ("GET", "/api/v1/products/{id}"),
    ("PATCH", "/api/v1/users/{id}/settings"),
    ("GET", "/api/v1/notifications"),
    ("POST", "/api/v1/auth/refresh"),
    ("GET", "/health"),
];
const QUERIES: [&str; 5] = [
    "SELECT u.id, u.email, u.status FROM users u WHERE u.id = ?",
    "SELECT o.* FROM orders o WHERE o.user_id = ? ORDER BY o.created_at DESC LIMIT 20",
    "UPDATE user_settings SET push_enabled = ?, updated_at = NOW() WHERE user_id = ?",
    "SELECT COUNT(*) FROM notifications WHERE user_id = ? AND read_at IS NULL",
    "INSERT INTO orders (user_id, product_id, amount, status) VALUES (?, ?, ?, ?)",
];
const JOBS: [&str; 4] = ["OrderSettlementJob", "PointExpireJob", "PushRetryJob", "CacheWarmupJob"];

/// 그럴듯한 백엔드 로그 한 줄. rng·now 를 주입할 수 있어 테스트에서 결과가 고정된다
pub fn fake_log_line(rng: &mut Rng, now_ms: i64) -> String {
    let ts = format_timestamp(now_ms);
    let worker = format!("[http-worker-{}]", rng.int(1, 8));
    let roll = rng.float();
    if roll < 0.55 {
        let (method, path) = *rng.pick(&ROUTES);
        let url = path.replace("{id}", &rng.int(1000, 99999).to_string());
        let status =
            if rng.float() < 0.94 { if method == "POST" { 201 } else { 200 } } else { *rng.pick(&[400, 401, 404]) };
        return format!("{ts} INFO  {worker} {method} {url} {status} {}ms", rng.int(2, 180));
    }
    if roll < 0.85 {
        return format!("{ts} DEBUG {worker} query: {} ({}ms)", rng.pick(&QUERIES), rng.int(1, 40));
    }
    if roll < 0.95 {
        let job = rng.pick(&JOBS);
        return format!("{ts} INFO  [scheduler] {job} processed={} elapsed={}ms", rng.int(0, 500), rng.int(30, 2400));
    }
    format!("{ts} WARN  {worker} slow query detected ({}ms) — consider adding an index", rng.int(300, 1200))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};

    #[test]
    fn fake_server_log_with_tweet_timestamp_format() {
        let now = Local.with_ymd_and_hms(2026, 11, 27, 10, 31, 2).unwrap().timestamp_millis() + 114;
        let mut rng = Rng::new(7);
        for _ in 0..200 {
            let line = fake_log_line(&mut rng, now);
            assert!(line.starts_with("2026-11-27 10:31:02.114 "), "{line}");
            let rest = &line[24..];
            assert!(
                ["INFO  [http-worker-", "DEBUG [http-worker-", "WARN  [http-worker-", "INFO  [scheduler]"]
                    .iter()
                    .any(|p| rest.starts_with(p)),
                "{line}"
            );
            assert!(!line.contains("{id}") && !line.contains('@'), "{line}");
        }
    }
}

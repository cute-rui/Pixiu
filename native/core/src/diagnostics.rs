//! Temporary local diagnostics. Never write a profile, subscription or request
//! argument to the session. Hide common credential-bearing messages on export.
use regex::Regex;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn event(source: &str, level: &str, message: &str) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!(
        "{:02}:{:02}:{:02}.{:03}Z {level} [{source}] {message}",
        ms / 3600000 % 24,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub fn scrub(text: &str) -> String {
    static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?i)authorization|bearer\s|cookie\b|token\b|password|passwd|private[ _-]?key|pre[ _-]?shared[ _-]?key|setup[ _-]?key|secret|\bpsk\b|-----BEGIN|\b(?:[a-z]+|socks5)://[^\s/]+[/@?]|\b(?:ss|ssr|vmess|vless|trojan)://|[a-z0-9+/]{43}="#
    ).unwrap()
    });
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if !out.is_empty() {
            out.push('\n')
        }
        if PRIVATE.is_match(line) {
            out.push_str("[Pixiu] 已隐藏可能包含凭据的日志");
        } else {
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
#[test]
fn credentials_are_not_exported() {
    let logs = scrub(
        "info connected\ndebug setup-key=test\nAuthorization: Bearer value\nhttps://x.example/user/secret-value\nss://data\nprivateKey=key\nwarning refused",
    );
    assert_eq!(logs.matches("已隐藏").count(), 5);
    assert!(
        !logs.contains("value")
            && logs.starts_with("info connected")
            && logs.ends_with("warning refused")
    );
}

//! GitHub's latest endpoint omits the rolling main prerelease. Use the public
//! releases feed and the native workflow's increasing run number, never SHA order.
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

pub const VERSION: &str = env!("PIXIU_VERSION_NAME");
pub const FEED: &str = "https://api.github.com/repos/cute-rui/Pixiu/releases?per_page=30";
pub const PAGE: &str = "https://github.com/cute-rui/Pixiu/releases";

#[derive(Debug, Serialize)]
pub struct Update {
    pub version: String,
    pub url: String,
}

fn asset() -> Option<&'static str> {
    use std::env::consts::{ARCH, OS};
    Some(match (OS, ARCH) {
        ("android", "aarch64") => "pixiu-android-arm64-v8a.apk",
        ("android", "x86_64") => "pixiu-android-x86_64.apk",
        ("linux", "x86_64") => "pixiu-linux-amd64.tar.gz",
        ("macos", "aarch64") => "pixiu-darwin-arm64.tar.gz",
        ("windows", "x86_64") => "pixiu-windows-amd64.zip",
        ("ios", _) if cfg!(target_abi = "sim") => "Pixiu-simulator.zip",
        ("ios", _) => "Pixiu-unsigned.ipa",
        _ => return None,
    })
}

type Version = [u32; 3];

fn version(raw: &str) -> Option<Version> {
    let mut parts = raw.split('.');
    let mut parsed = [0; 3];
    for n in &mut parsed {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(parsed)
}

pub fn check(body: &str) -> Result<Option<Update>> {
    let releases: Vec<Value> = serde_json::from_str(body).context("GitHub 发布信息无效")?;
    let current = version(env!("CARGO_PKG_VERSION")).context("当前版本号无效")?;
    let build = option_env!("GITHUB_RUN_NUMBER").and_then(|s| s.parse().ok());
    select(
        &releases,
        asset().context("当前平台没有安装包")?,
        current,
        build,
        env!("PIXIU_COMMIT"),
    )
}

fn select(
    releases: &[Value],
    file: &str,
    local: Version,
    build: Option<u64>,
    sha: &str,
) -> Result<Option<Update>> {
    let mut compatible = false;
    let mut latest = None;
    for release in releases {
        if release["draft"] != false {
            continue;
        }
        let Some(tag) = release["tag_name"].as_str() else {
            continue;
        };
        let target = release["target_commitish"].as_str().unwrap_or("");
        let (label, number, run) = if tag == "prerelease" && release["prerelease"] == true {
            let Some((label, run)) = release["body"]
                .as_str()
                .and_then(|body| {
                    body.lines().find_map(|line| {
                        line.trim()
                            .strip_prefix("<!-- pixiu-build ")
                            .and_then(|s| s.strip_suffix(" -->"))
                    })
                })
                .and_then(|s| s.split_once(' '))
            else {
                continue;
            };
            let Some((base, short)) = label.split_once('+') else {
                continue;
            };
            let (Some(number), Ok(run)) = (version(base), run.parse::<u64>()) else {
                continue;
            };
            if target.len() != 40
                || !target.bytes().all(|b| b.is_ascii_hexdigit())
                || short.len() != 7
                || !target.starts_with(short)
                || run == 0
            {
                continue;
            }
            (label, number, run)
        } else {
            let label = tag.strip_prefix('v').unwrap_or(tag);
            let Some(number) = version(label) else {
                continue;
            };
            if release["prerelease"] != false {
                continue;
            }
            (label, number, 0)
        };
        let url = format!("{PAGE}/download/{tag}/{file}");
        if !release["assets"].as_array().is_some_and(|assets| {
            assets.iter().any(|item| {
                item["name"] == file
                    && item["state"] == "uploaded"
                    && item["browser_download_url"] == url
            })
        }) {
            continue;
        }
        compatible = true;
        if (!sha.is_empty() && target == sha)
            || number < local
            || (number == local && !build.is_some_and(|b| run > b))
        {
            continue;
        }
        let key = (number, run);
        if latest.as_ref().is_none_or(|(k, _)| key > *k) {
            latest = Some((
                key,
                Update {
                    version: label.to_owned(),
                    url,
                },
            ));
        }
    }
    anyhow::ensure!(compatible, "暂未找到适用于此设备的发布包，请稍后重试");
    Ok(latest.map(|(_, update)| update))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const FILE: &str = "pixiu-android-arm64-v8a.apk";
    const REMOTE: &str = "abc1234abc1234abc1234abc1234abc1234abc12";
    fn release(tag: &str) -> Value {
        json!({"draft":false, "prerelease":tag=="prerelease","tag_name":tag,
            "target_commitish": REMOTE, "body":"Notes\r\n<!-- pixiu-build 0.3.0+abc1234 27 -->\r\n",
            "assets":[{"name":FILE,"state":"uploaded","browser_download_url":format!("{PAGE}/download/{tag}/{FILE}")}]})
    }

    #[test]
    fn rolling_checks_build_order_and_commit_identity() {
        let list = [release("prerelease")];
        let check = |n, sha| select(&list, FILE, [0, 3, 0], n, sha).unwrap();
        assert_eq!(check(Some(26), "other").unwrap().version, "0.3.0+abc1234");
        assert!(check(Some(26), REMOTE).is_none());
        assert!(check(Some(28), "other").is_none());
        assert!(check(None, "").is_none());
    }

    #[test]
    fn stable_versions_sort_numerically_and_invalid_assets_are_ignored() {
        let mut draft = release("v1.0.0");
        draft["draft"] = true.into();
        let list = [
            release("v0.9.1"),
            release("v0.10.0"),
            draft,
            release("nsh-prerelease"),
        ];
        let update = select(&list, FILE, [0, 3, 0], None, "").unwrap().unwrap();
        assert_eq!(update.url, format!("{PAGE}/download/v0.10.0/{FILE}"));
        let mut bad = release("prerelease");
        bad["target_commitish"] = "main".into();
        let mut wrong_host = release("v2.0.0");
        wrong_host["assets"][0]["browser_download_url"] = "https://example.org/app.apk".into();
        assert!(select(&[bad, wrong_host], FILE, [0, 3, 0], Some(1), "").is_err());
        assert!(select(&list, "other.apk", [0, 3, 0], Some(1), "").is_err());
        assert!(check("{}").is_err());
    }
}

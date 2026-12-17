use pixiu_core::Profile;
use serde_json::{Value, json};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn execute(op: &'static str, arg: &str) -> Result<Value, String> {
    let arg = arg.to_owned();
    nsh_core::prelude::blocking(move || desktop(op, &arg))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn desktop(op: &str, arg: &str) -> anyhow::Result<Value> {
    use anyhow::{Context, bail, ensure};
    use pixiu_core::desktop::{Desktop, fetch};
    use std::process::Command;
    let d = Desktop::open()?;
    let nb = |args: &[&str]| d.netbird(args);
    let mut v = json!({});
    let text = match op {
        "load" | "status" | "start" | "stop" | "up" | "down" => {
            match op {
                "up" => {
                    d.check_wifi(false)?;
                    v["output"] = nb(&["up"])?.into();
                }
                "down" => {
                    nb(&["down"])?;
                }
                "start" => {
                    d.start(false)?;
                }
                "stop" => d.stop()?,
                "load" => {
                    v["profile"] = d.profile()?.yaml()?.into();
                    v["wifi"] = d.settings.wifi_blacklist.join("\n").into();
                    v["url"] = d.settings.remote.clone().into();
                }
                _ => {}
            }
            let mut status = d
                .nb_status()
                .unwrap_or_else(|e| json!({"daemonStatus":"不可用","notice":e.to_string()}));
            status["engine"] = d.status()?.into();
            let mut selected = String::new();
            if status["engine"] != "stopped" {
                if let Ok(p) = d.profile() {
                    let group = if p.0["mode"].as_str() == Some("global") {
                        Some("GLOBAL")
                    } else {
                        p.selector()
                    };
                    if let Some(group) = group {
                        if let Ok(info) = d.group(group) {
                            selected = info["now"].as_str().unwrap_or("").into();
                        }
                    }
                }
            }
            v["selected"] = selected.into();
            v["status"] = status;
            return Ok(v);
        }
        "wifi" => {
            d.save_wifi(arg)?;
            return Ok(json!({"message":"黑名单已保存"}));
        }
        "discover" => return Ok(json!({"url":d.discover()?,"message":"已发现地址，确认后导入"})),
        "save-profile" | "list-profiles" => {
            if op == "save-profile" {
                d.snapshot(arg)?;
            }
            return Ok(
                json!({"output":d.snapshots()?.join("\n"), "message":if op == "save-profile" { "配置已另存" } else { "本地配置" }}),
            );
        }
        "restore" => {
            let p = d.restore(arg)?;
            return Ok(json!({"profile":p.yaml()?,"message":"已应用本地配置","selected":""}));
        }
        "apply" | "subscribe" => {
            let p = Profile::parse(&if op == "apply" {
                arg.to_owned()
            } else {
                fetch(arg)?
            })?;
            d.apply(&p)?;
            return Ok(json!({"profile":p.yaml()?,"message":"配置已保存"}));
        }
        "select" => {
            let p = d.profile()?;
            let group = if p.0["mode"].as_str() == Some("global") {
                Some("GLOBAL")
            } else {
                p.selector()
            }
            .ok_or_else(|| anyhow::anyhow!("需要 select 代理组"))?;
            d.select(group, arg)?;
            return Ok(json!({"selected":arg,"message":"已选择节点"}));
        }
        "native" => {
            #[cfg(target_os = "macos")]
            Command::new("open").args(["-a", "NetBird"]).spawn()?;
            #[cfg(not(target_os = "macos"))]
            Command::new("netbird-ui").spawn()?;
            return Ok(json!({"message":"已请求打开 NetBird"}));
        }
        "folder" => {
            std::fs::create_dir_all(&d.dir)?;
            Command::new(if cfg!(windows) {
                "explorer"
            } else if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            })
            .arg(&d.dir)
            .spawn()?;
            return Ok(json!({"message":"已打开目录"}));
        }
        "routes" | "select-route" | "deselect-route" => {
            if op != "routes" {
                ensure!(!arg.trim().is_empty(), "请输入网络名称");
                if op == "select-route" {
                    nb(&["networks", "select", "--append", "--", arg])?;
                } else {
                    nb(&["networks", "deselect", "--", arg])?;
                }
                if d.status()? != "stopped" {
                    d.apply(&d.profile()?)?;
                }
            }
            nb(&["networks", "list"])?
        }
        "logs" => d.logs()?,
        "details" => nb(&["status", "--detail"])?,
        "login" => {
            if arg.is_empty() {
                nb(&["login"])?
            } else {
                nb(&["login", "--management-url", arg])?
            }
        }
        "extend" => nb(&["login", "--extend"])?,
        "profiles" => nb(&["profile", "list"])?,
        "add-profile" | "switch-profile" => nb(&[
            "profile",
            if op == "add-profile" { "add" } else { "select" },
            "--",
            arg,
        ])?,
        "close" | "connections" => {
            if op == "close" {
                ensure!(
                    !arg.is_empty() && arg.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
                    "连接 ID 无效"
                );
                d.api("DELETE", &format!("/connections/{arg}"), None)?;
            }
            let c = d.api("GET", "/connections", None)?;
            connection_lines(&c)
        }
        "flush" => {
            d.api("POST", "/cache/dns/flush", None)?;
            "DNS 缓存已清除".into()
        }
        "memory" => {
            let stats = d.api("GET", "/connections", None)?;
            format!(
                "内存用量    {} B",
                stats["memory"].as_u64().context("Mihomo 未报告内存用量")?
            )
        }
        "version" | "groups" | "rules" | "rule-providers" | "proxy-providers" => {
            serde_json::to_string_pretty(&d.api(
                "GET",
                match op {
                    "version" => "/version",
                    "groups" => "/proxies",
                    "rule-providers" => "/providers/rules",
                    "proxy-providers" => "/providers/proxies",
                    _ => "/rules",
                },
                None,
            )?)?
        }
        _ => bail!("未知操作"),
    };
    Ok(json!({"output":text,"message":"已完成"}))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub async fn execute(op: &'static str, arg: &str) -> Result<Value, String> {
    use nsh_core::prelude::host_call;
    let mut arg = arg.to_owned();
    let mut op = op;
    if op == "subscribe" {
        let raw = host_call("pixiu", json!({"op":"fetch","arg":arg}))
            .await
            .map_err(|e| e.to_string())?;
        arg = raw.as_str().ok_or("订阅内容无效")?.to_owned();
        op = "apply";
    }
    if op == "apply" {
        arg = Profile::parse(&arg)
            .and_then(|p| p.yaml())
            .map_err(|e| e.to_string())?;
    }
    if matches!(op, "connections" | "close") {
        if op == "close" {
            if arg.is_empty() {
                return Err("请输入连接 ID".into());
            }
            host_call("pixiu", json!({"op":"close","arg":arg}))
                .await
                .map_err(|e| e.to_string())?;
        }
        let raw = host_call("pixiu", json!({"op":"connections","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        let c: Value =
            serde_json::from_str(raw.as_str().unwrap_or("")).map_err(|e| e.to_string())?;
        return Ok(json!({"output":connection_lines(&c)}));
    }
    let mut result = host_call("pixiu", json!({"op":op,"arg":arg}))
        .await
        .map_err(|e| e.to_string())?;
    if op == "load" && result["profile"].as_str().unwrap_or("").is_empty() {
        result["profile"] = pixiu_core::DEFAULT.into();
    }
    if op == "apply" {
        result["profile"] = arg.into();
    }
    if matches!(op, "apply" | "select") {
        let p = Profile::parse(result["profile"].as_str().unwrap_or(pixiu_core::DEFAULT))
            .map_err(|e| e.to_string())?;
        let node = result["selected"].as_str().unwrap_or("");
        let mode = p.0["mode"].as_str().unwrap_or("rule");
        let level = p.0["log-level"].as_str().unwrap_or("info");
        if mode != "global" || !node.is_empty() {
            let opts = json!({"Mode":mode,"Level":level,"Node":node});
            host_call("pixiu", json!({"op":"settings","arg":opts.to_string()}))
                .await
                .map_err(|e| e.to_string())?;
        } else {
            result["message"] = "已保存，请先选择出口".into();
        }
    }
    Ok(result)
}

fn connection_lines(c: &Value) -> String {
    let mut lines = vec![format!(
        "↓ {} B    ↑ {} B",
        c["downloadTotal"], c["uploadTotal"]
    )];
    for row in c["connections"].as_array().into_iter().flatten() {
        let meta = &row["metadata"];
        let dest = meta["host"]
            .as_str()
            .filter(|x| !x.is_empty())
            .or_else(|| meta["destinationIP"].as_str())
            .unwrap_or("?");
        lines.push(format!(
            "{}    {}:{}    {}    {}",
            row["id"], dest, meta["destinationPort"], row["rule"], row["chains"]
        ));
    }
    lines.join("\n")
}

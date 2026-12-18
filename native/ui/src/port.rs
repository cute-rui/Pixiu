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
            v["traffic"] = if status["engine"] != "stopped" {
                d.api("GET", "/connections", None).unwrap_or_default()
            } else {
                Value::Null
            };
            v["status"] = status;
            return Ok(v);
        }
        "wifi" => {
            d.save_wifi(arg)?;
            return Ok(json!({"wifi":arg,"message":"网络限制已保存"}));
        }
        "discover" => return Ok(json!({"url":d.discover()?,"message":"已发现地址，确认后导入"})),
        "save-profile" | "list-profiles" => {
            if op == "save-profile" {
                d.snapshot(arg)?;
            }
            return Ok(
                json!({"saved":d.snapshots()?, "message":if op == "save-profile" { "配置已另存" } else { "本地配置" }}),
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
            if d.status()? == "stopped" {
                d.start(false)?;
            }
            d.select(group, arg)?;
            return Ok(json!({"selected":arg,"message":"已选择节点"}));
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
            return Ok(json!({"routes":routes(&nb(&["networks","list"])?) }));
        }
        "logs" => {
            if d.dir.join("mihomo.log").is_file() {
                d.logs()?
            } else {
                String::new()
            }
        }
        "details" => nb(&["status", "--detail"])?,
        "login" => {
            if arg.is_empty() {
                nb(&["login"])?
            } else {
                nb(&["login", "--management-url", arg])?
            }
        }
        "extend" => nb(&["login", "--extend"])?,
        "server" => {
            let [url, key]: [String; 2] = serde_json::from_str(arg)?;
            d.login(&url, &key)?;
            return Ok(json!({"message":"已登录网络"}));
        }
        "service" => {
            if nb(&["service", "start"]).is_err() {
                nb(&["service", "install"]).context(
                    "请以管理员权限执行 netbird service install 和 netbird service start",
                )?;
                nb(&["service", "start"]).context("请以管理员权限执行 netbird service start")?;
            }
            return Ok(json!({"message":"已启动 NetBird 服务"}));
        }
        "profiles" => {
            let raw = nb(&["profile", "list", "--show-id"])?;
            return Ok(json!({"profiles":profiles(&raw)}));
        }
        "rename-profile" => {
            let [id, name]: [String; 2] = serde_json::from_str(arg)?;
            nb(&["profile", "rename", "--", &id, &name])?
        }
        "add-profile" | "switch-profile" | "remove-profile" => nb(&[
            "profile",
            match op {
                "add-profile" => "add",
                "switch-profile" => "select",
                _ => "remove",
            },
            "--",
            arg,
        ])?,
        "close" | "connections" => {
            if op == "close" {
                d.close_connection(arg)?;
            }
            let c = if d.status()? == "stopped" {
                Value::Null
            } else {
                d.api("GET", "/connections", None)?
            };
            return Ok(json!({"traffic":c}));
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
            let data = d.api(
                "GET",
                match op {
                    "version" => "/version",
                    "groups" => "/proxies",
                    "rule-providers" => "/providers/rules",
                    "proxy-providers" => "/providers/proxies",
                    _ => "/rules",
                },
                None,
            )?;
            let mut items = Vec::new();
            if op == "rules" {
                for r in data["rules"].as_array().into_iter().flatten() {
                    items.push(json!({"name":format!("{}  {}",super::shown(&r["type"]),r["payload"].as_str().unwrap_or("")),"detail":r["proxy"]}));
                }
            } else {
                for (name, r) in data[if op == "groups" {
                    "proxies"
                } else {
                    "providers"
                }]
                .as_object()
                .into_iter()
                .flatten()
                {
                    if op == "groups" && !r["all"].is_array() {
                        continue;
                    }
                    let detail = if op == "groups" {
                        format!(
                            "{}  ·  {}",
                            super::shown(&r["type"]),
                            super::shown(&r["now"])
                        )
                    } else {
                        format!(
                            "{}  ·  {} 条",
                            super::shown(&r["vehicleType"]),
                            r["ruleCount"]
                                .as_u64()
                                .unwrap_or_else(
                                    || r["proxies"].as_array().map_or(0, Vec::len) as u64
                                )
                        )
                    };
                    items.push(json!({"name":name,"detail":detail}));
                }
            }
            return Ok(json!({"records":items}));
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
    // A NetBird default route and a Mihomo exit cannot both own the
    // mobile VPN. Preserve every selected private prefix during a handoff.
    if matches!(op, "select" | "select-route") {
        let state = host_call("pixiu", json!({"op":"routes","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        let target = (op == "select-route").then_some(arg.as_str());
        let (clear, remove) = handoff(&state, target);
        if clear {
            host_call("pixiu", json!({"op":"clear","arg":""}))
                .await
                .map_err(|e| e.to_string())?;
        }
        for name in remove {
            host_call("pixiu", json!({"op":"deselect-route","arg":name}))
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    if op == "subscribe" {
        let raw = host_call("pixiu", json!({"op":"fetch","arg":arg}))
            .await
            .map_err(|e| e.to_string())?;
        arg = raw.as_str().ok_or("订阅内容无效")?.to_owned();
        op = "apply";
    }
    if op == "apply" {
        let p = Profile::parse(&arg).map_err(|e| e.to_string())?;
        arg = p.yaml().map_err(|e| e.to_string())?;
        let state = host_call("pixiu", json!({"op":"status","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        let connected = matches!(
            state["status"]["daemonStatus"].as_str(),
            Some("Connected" | "已连接" | "connected")
        );
        let previous = state["selected"].as_str().unwrap_or("");
        let valid = p
            .nodes()
            .as_array()
            .is_some_and(|a| a.iter().any(|n| n["name"] == previous));
        if !valid && !previous.is_empty() && connected {
            host_call("pixiu", json!({"op":"clear","arg":""}))
                .await
                .map_err(|e| e.to_string())?;
        }
        if !connected || !valid {
            op = "store";
        }
    }
    #[cfg(target_os = "ios")]
    if matches!(op, "connections" | "logs" | "details") {
        let state = host_call("pixiu", json!({"op":"status","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        if state["status"]["daemonStatus"] != "Connected" {
            return Ok(json!({"traffic":null,"output":""}));
        }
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
        return Ok(json!({"traffic":c}));
    }
    let mut result = host_call("pixiu", json!({"op":op,"arg":arg}))
        .await
        .map_err(|e| e.to_string())?;
    if op == "load" && result["profile"].as_str().unwrap_or("").is_empty() {
        result["profile"] = pixiu_core::DEFAULT.into();
    }
    if matches!(op, "status" | "load")
        && matches!(
            result["status"]["daemonStatus"].as_str(),
            Some("Connected" | "已连接" | "connected")
        )
    {
        if let Ok(v) = host_call("pixiu", json!({"op":"connections","arg":""})).await {
            result["traffic"] = serde_json::from_str(v.as_str().unwrap_or("")).unwrap_or_default();
        }
    } else if matches!(op, "status" | "load") {
        result["traffic"] = Value::Null;
    }
    if matches!(op, "apply" | "store") {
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

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn profiles(raw: &str) -> Vec<Value> {
    raw.lines()
        .skip(1)
        .filter_map(|line| {
            let (id, name) = line.trim().split_once(char::is_whitespace)?;
            let active = name.ends_with('✓');
            Some(json!({"id":id,"name":name.trim_end_matches('✓').trim(),"active":active}))
        })
        .collect()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn routes(raw: &str) -> Vec<Value> {
    let mut items = vec![];
    for line in raw.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("- ID: ") {
            items.push(json!({"name":name,"selected":false}));
        } else if let Some(item) = items.last_mut() {
            if let Some(network) = line
                .strip_prefix("Domains: ")
                .or_else(|| line.strip_prefix("Network: "))
            {
                item["network"] = network.into();
            } else if let Some(state) = line.strip_prefix("Status: ") {
                item["selected"] = (state == "Selected").into();
            }
        }
    }
    items
}

#[test]
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn reads_cli_lists() {
    let list = profiles("ID   NAME    ACTIVE\nabc  Team A  ✓\ndef  Home");
    assert_eq!(list[0], json!({"id":"abc","name":"Team A","active":true}));
    assert_eq!(list[1]["active"], false);
    let list = routes(
        " - ID: Test route\n  Network: 10.0.0.0/8\n Status: Not Selected\n - ID: dns\n Domains: a, b\n Status: Selected\n Resolved IPs: -",
    );
    assert_eq!(
        list[0],
        json!({"name":"Test route","network":"10.0.0.0/8","selected":false})
    );
    assert_eq!(
        list[1],
        json!({"name":"dns","network":"a, b","selected":true})
    );
}

#[cfg(any(target_os = "ios", target_os = "android", test))]
fn handoff(state: &Value, target: Option<&str>) -> (bool, Vec<String>) {
    let defaults = state["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|route| {
            route["network"]
                .as_str()
                .unwrap_or("")
                .split(',')
                .any(|net| matches!(net.trim(), "0.0.0.0/0" | "::/0"))
        })
        .collect::<Vec<_>>();
    if let Some(route) = target {
        if !defaults.iter().any(|r| r["name"] == route) {
            return (false, vec![]);
        }
    }
    (
        target.is_some(),
        defaults
            .into_iter()
            .filter(|r| r["selected"] == true)
            .filter_map(|r| r["name"].as_str())
            .filter(|name| Some(*name) != target)
            .map(str::to_owned)
            .collect(),
    )
}

#[test]
fn exit_handoff_leaves_private_routes_alone() {
    let state = json!({"routes":[
        {"name":"private","network":"10.0.0.0/8","selected":true},
        {"name":"primary","network":"0.0.0.0/0, ::/0","selected":true},
        {"name":"backup","network":"::/0","selected":false}
    ]});
    assert_eq!(handoff(&state, None), (false, vec!["primary".into()]));
    assert_eq!(handoff(&state, Some("private")), (false, vec![]));
    assert_eq!(
        handoff(&state, Some("backup")),
        (true, vec!["primary".into()])
    );
}

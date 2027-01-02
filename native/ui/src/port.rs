use pixiu_core::Profile;
use serde_json::{Value, json};

pub(super) fn connected(status: &Value) -> bool {
    matches!(
        status["daemonStatus"].as_str(),
        Some("Connected" | "已连接" | "connected")
    )
}

pub fn is_exit(route: &Value) -> bool {
    route["network"]
        .as_str()
        .unwrap_or("")
        .split(',')
        .any(|net| matches!(net.trim(), "0.0.0.0/0" | "::/0"))
}

#[cfg(any(not(target_os = "android"), test))]
fn validate_route(routes: &Value, name: &str, exit: bool) -> Result<(), String> {
    if !name.is_empty()
        && routes
            .as_array()
            .into_iter()
            .flatten()
            .any(|r| r["name"] == name && is_exit(r) == exit)
    {
        Ok(())
    } else {
        Err("路由已变化，请刷新后重试".into())
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn execute(op: &'static str, arg: &str) -> Result<Value, String> {
    let arg = arg.to_owned();
    nsh_core::prelude::blocking(move || desktop(op, &arg))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

// Read from the active daemon profile, including while disconnected. Only
// pass displayable fields to the shell, never the full configuration dump.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn desktop_preferences(config: &Value) -> Value {
    let managed = config["mDMManagedFields"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|key| key == "managementURL" || key == "disableUpdateSettings");
    let mut prefs = json!({});
    for (key, field) in [
        ("rosen", "rosenpassEnabled"),
        ("permissive", "rosenpassPermissive"),
        ("ipv6", "disableIpv6"),
        ("dns", "disableDns"),
        ("inbound", "blockInbound"),
        ("clientRoutes", "disableClientRoutes"),
        ("serverRoutes", "disableServerRoutes"),
        ("ssh", "serverSSHAllowed"),
        ("sftp", "enableSSHSFTP"),
        ("jobs", "remoteJobsAllowed"),
        ("auto", "disableAutoConnect"),
        ("lan", "blockLanAccess"),
        ("monitor", "networkMonitor"),
    ] {
        if let Some(enabled) = config[field].as_bool() {
            prefs[key] = enabled.into();
        }
    }
    if let Some(key) = config["preSharedKey"].as_str() {
        prefs["hasPsk"] = (!key.is_empty()).into();
    }
    json!({"management":{"address":config["managementUrl"],"managed":managed},
           "preferences":prefs,"readOnly":true})
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn desktop(op: &str, arg: &str) -> anyhow::Result<Value> {
    use anyhow::{Context, bail};
    use pixiu_core::desktop::{Desktop, fetch};
    use std::process::Command;
    if op == "check-release" {
        return Ok(json!({"release": pixiu_core::desktop::check_release()?}));
    }
    let d = Desktop::open()?;
    let nb = |args: &[&str]| d.netbird(args);
    let list = || -> anyhow::Result<Value> { Ok(routes(&nb(&["networks", "list"])?).into()) };
    let release_exits = || -> anyhow::Result<()> {
        if d.nb_status().is_ok_and(|status| connected(&status)) {
            for name in other_exits(&list()?, None) {
                nb(&["networks", "deselect", "--", &name])?;
            }
        }
        Ok(())
    };
    let mut v = json!({});
    let text = match op {
        "local-rules" => return Ok(json!({"localRules":d.local_rules()?.json()?})),
        "save-local-rules" => {
            use pixiu_core::local_rules::Groups;
            let (before, next): (Groups, Groups) = serde_json::from_str(arg)?;
            let saved = d.edit_local_rules(|groups| {
                anyhow::ensure!(
                    *groups == before,
                    "本机规则组已在其他窗口更改，请返回并刷新"
                );
                *groups = next;
                Ok(())
            })?;
            return Ok(json!({"localRules":saved.json()?,"message":"规则组已保存"}));
        }
        "load" | "status" | "start" | "stop" | "up" | "down" => {
            let mut loaded = None;
            match op {
                "up" => {
                    d.check_wifi(false)?;
                    v["output"] = nb(&["up"])?.into();
                }
                "down" => {
                    nb(&["down"])?;
                }
                "start" => {
                    d.check_wifi(false)?;
                    release_exits()?;
                    d.start(false)?;
                }
                "stop" => d.stop()?,
                "load" => {
                    let profile = d.profile()?;
                    v["profile"] = profile.yaml()?.into();
                    loaded = Some(profile);
                    v["wifi"] = d.settings.wifi_blacklist.join("\n").into();
                    v["url"] = d.settings.remote.clone().into();
                }
                _ => {}
            }
            let mut status = d
                .nb_status()
                .unwrap_or_else(|e| json!({"daemonStatus":"不可用","notice":e.to_string()}));
            if op == "status" && arg == "devices" {
                v["status"] = status;
                return Ok(v);
            }
            v["routes"] = if connected(&status) {
                list().unwrap_or_default()
            } else {
                json!([])
            };
            status["engine"] = d.status()?.into();
            let mut selected = String::new();
            if status["engine"] != "stopped" {
                if let Some(p) = loaded.or_else(|| d.profile().ok()) {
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
            if arg != "nodes" {
                v["traffic"] = if status["engine"] != "stopped" {
                    d.traffic().unwrap_or_default()
                } else {
                    Value::Null
                };
            }
            v["status"] = status;
            return Ok(v);
        }
        "wifi" => {
            d.save_wifi(arg)?;
            return Ok(json!({"wifi":arg,"message":"网络限制已保存"}));
        }
        "discover" => return Ok(json!({"discovery":d.discover_urls()?})),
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
        "test-node" => return Ok(json!({"delay":d.test_node(arg)?})),
        "select" => {
            let p = d.profile()?;
            let group = if p.0["mode"].as_str() == Some("global") {
                Some("GLOBAL")
            } else {
                p.selector()
            }
            .ok_or_else(|| anyhow::anyhow!("需要 select 代理组"))?;
            let stopped = d.status()? == "stopped";
            if stopped {
                d.check_wifi(false)?;
            }
            release_exits()?;
            if stopped {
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
        "routes" => return Ok(json!({"routes":list()?})),
        "select-route" | "deselect-route" | "select-exit" | "deselect-exit" => {
            let before = list()?;
            let exit = op.ends_with("-exit");
            validate_route(&before, arg, exit).map_err(anyhow::Error::msg)?;
            if op.starts_with("select") {
                if exit {
                    if d.status()? != "stopped" {
                        d.stop()?;
                    }
                    for name in other_exits(&before, Some(arg)) {
                        nb(&["networks", "deselect", "--", &name])?;
                    }
                }
                nb(&["networks", "select", "--append", "--", arg])?;
            } else {
                nb(&["networks", "deselect", "--", arg])?;
            }
            if !exit && d.status()? != "stopped" {
                d.apply(&d.profile()?)?;
            }
            return Ok(json!({"routes":list()?}));
        }
        "logs" => return d.debug_capture("read"),
        "debug" => return d.debug_capture(arg),
        "details" => nb(&["status", "--detail"])?,
        "extend" => nb(&["login", "--extend"])?,
        "server-info" | "preferences" => {
            let config = d.nb_config();
            let mut result = desktop_preferences(&config);
            if op == "preferences" {
                if result["preferences"]
                    .as_object()
                    .is_none_or(|p| p.is_empty())
                {
                    bail!("无法读取连接偏好，请检查 NetBird 服务和版本");
                }
            } else {
                result["management"]["address"] = d.management_address(&config)?.into();
            }
            return Ok(result);
        }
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
            let mut result = json!({});
            result["traffic"] = c;
            return Ok(result);
        }
        "flush" => {
            d.api("POST", "/cache/dns/flush", None)?;
            "DNS 缓存已清除".into()
        }
        "groups" | "rules" | "rule-providers" | "proxy-providers" => {
            let data = d.inspect(op)?;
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

#[cfg(any(target_os = "android", target_os = "ios", test))]
fn discovery(v: Value) -> Result<Value, String> {
    match v["kind"].as_str() {
        Some("url") => {
            let mut urls = Vec::new();
            for url in v["urls"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if url.starts_with("https://") && !urls.contains(&url) {
                    urls.push(url);
                }
            }
            if !urls.is_empty() {
                return Ok(json!({"discovery":urls}));
            }
            Err("订阅地址无效".into())
        }
        Some("missing") if v["host"] == "" => Err("管理服务器需要使用域名才能发现订阅".into()),
        Some("missing") => Err("当前管理域名没有发布订阅".into()),
        Some("rejected") => Err("发现的订阅地址不可用，请联系管理员".into()),
        _ => Err("订阅查询失败，请检查管理地址、DNS 或网络后重试".into()),
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub async fn execute(op: &'static str, arg: &str) -> Result<Value, String> {
    use nsh_core::prelude::host_call;
    if op == "check-release" {
        let response = host_call(
            "pixiu",
            json!({"op":"fetch", "arg":pixiu_core::release::FEED}),
        )
        .await
        .map_err(|_| "无法连接 GitHub，请稍后重试".to_owned())?;
        let release = pixiu_core::release::check(response.as_str().unwrap_or_default())
            .map_err(|e| e.to_string())?;
        return Ok(json!({"release":release}));
    }
    let mut arg = arg.to_owned();
    let mut op = op;
    // Android serializes handoffs with auto-restore in the VPN service.
    #[cfg(target_os = "ios")]
    if matches!(
        op,
        "select" | "select-exit" | "deselect-exit" | "select-route" | "deselect-route"
    ) {
        let state = host_call("pixiu", json!({"op":"routes","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        let routes = &state["routes"];
        if op != "select" {
            validate_route(routes, &arg, op.ends_with("-exit"))?;
        }
        if matches!(op, "select" | "select-exit") {
            let target = (op == "select-exit").then_some(arg.as_str());
            if target.is_some() {
                host_call("pixiu", json!({"op":"clear","arg":""}))
                    .await
                    .map_err(|e| e.to_string())?;
            }
            for name in other_exits(routes, target) {
                host_call("pixiu", json!({"op":"deselect-route","arg":name}))
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        op = match op {
            "select-exit" => "select-route",
            "deselect-exit" => "deselect-route",
            other => other,
        };
    }
    if op == "subscribe" {
        let raw = host_call("pixiu", json!({"op":"fetch","arg":arg}))
            .await
            .map_err(|e| e.to_string())?;
        arg = raw.as_str().ok_or("订阅内容无效")?.to_owned();
        op = "apply";
    }
    #[cfg(target_os = "android")]
    let mut keep_node = false;
    if op == "apply" {
        let p = Profile::parse(&arg).map_err(|e| e.to_string())?;
        arg = p.yaml().map_err(|e| e.to_string())?;
        let state = host_call("pixiu", json!({"op":"status","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        let connected = connected(&state["status"]);
        let previous = state["remembered"]
            .as_str()
            .or_else(|| state["selected"].as_str())
            .unwrap_or("");
        let valid = p
            .nodes()
            .as_array()
            .is_some_and(|a| a.iter().any(|n| n["name"] == previous));
        if !valid && !previous.is_empty() && connected {
            host_call("pixiu", json!({"op":"clear","arg":""}))
                .await
                .map_err(|e| e.to_string())?;
        }
        if !connected || !valid || state["selected"] != previous {
            #[cfg(target_os = "android")]
            {
                keep_node = valid;
            }
            op = "store";
        }
    }
    #[cfg(target_os = "ios")]
    if matches!(op, "connections" | "logs" | "details" | "debug") {
        let state = host_call("pixiu", json!({"op":"status","arg":""}))
            .await
            .map_err(|e| e.to_string())?;
        if state["status"]["daemonStatus"] != "Connected" {
            if op == "debug" && arg == "start" {
                return Err("请先连接 VPN，再开启调试模式".to_owned());
            }
            return Ok(json!({"traffic":null,"output":"","debug":"off"}));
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
        let mut result = json!({});
        result["traffic"] = c;
        return Ok(result);
    }
    let request = json!({"op":op,"arg":arg});
    #[cfg(target_os = "android")]
    let request = if op == "store" {
        json!({"op":op,"arg":json!({"profile":arg, "keep":keep_node}).to_string()})
    } else {
        request
    };
    let mut result = host_call("pixiu", request)
        .await
        .map_err(|e| e.to_string())?;
    if op == "test-node" {
        let probe: Value = serde_json::from_str(result.as_str().unwrap_or(""))
            .map_err(|_| "节点测试未完成，请重试".to_owned())?;
        if let Some(reason) = probe["failed"].as_str() {
            return Err(match reason {
                "tls" => "测试站点证书验证失败",
                "dns" => "无法解析节点地址",
                "closed" => "连接提前关闭",
                "network" => "节点连接失败，请检查内网和节点设置",
                _ => "节点配置或测试响应无效",
            }
            .into());
        }
        return Ok(probe);
    }
    if matches!(result["debug"].as_str(), Some("active" | "stopped")) {
        let text = result["output"].take();
        result["output"] = pixiu_core::diagnostics::scrub(text.as_str().unwrap_or("")).into();
    }
    if op == "save-local-rules" {
        result["localRules"].as_str().ok_or("无法保存本机规则组")?;
        result["message"] = "规则组已保存".into();
    }
    if op == "discover" {
        return discovery(result);
    }
    if op == "load" && result["profile"].as_str().unwrap_or("").is_empty() {
        result["profile"] = pixiu_core::DEFAULT.into();
    }
    if op == "status" && arg == "devices" {
        return Ok(result);
    }
    if matches!(op, "status" | "load") && connected(&result["status"]) {
        result["routes"] = host_call("pixiu", json!({"op":"routes","arg":""}))
            .await
            .ok()
            .and_then(|mut v| v.get_mut("routes").map(Value::take))
            .unwrap_or_default();
        if arg != "nodes" {
            if let Ok(v) = host_call("pixiu", json!({"op":"traffic","arg":""})).await {
                result["traffic"] =
                    serde_json::from_str(v.as_str().unwrap_or("")).unwrap_or_default();
            }
        }
    } else if matches!(op, "status" | "load") {
        result["traffic"] = Value::Null;
        result["routes"] = json!([]);
    }
    if matches!(op, "apply" | "store") {
        result["profile"] = arg.into();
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
fn daemon_settings_do_not_expose_the_raw_config() {
    let view = desktop_preferences(&json!({
        "managementUrl": "https://mesh.example.org:8443/team",
        "disableDns": true, "disableIpv6": false, "serverSSHAllowed": false,
        "preSharedKey": "not-for-display", "configFile": "private-path",
        "mDMManagedFields": ["managementURL"]
    }));
    assert_eq!(
        view,
        json!({
            "management": {"address":"https://mesh.example.org:8443/team","managed":true},
            "readOnly":true,
            "preferences":{"dns":true, "ipv6":false, "ssh":false, "hasPsk":true}
        })
    );
    assert!(desktop_preferences(&Value::Null)["management"]["address"].is_null());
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

#[cfg(any(not(target_os = "android"), test))]
fn other_exits(routes: &Value, keep: Option<&str>) -> Vec<String> {
    routes
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| is_exit(r) && r["selected"] == true)
        .filter_map(|r| r["name"].as_str())
        .filter(|name| Some(*name) != keep)
        .map(str::to_owned)
        .collect()
}

#[test]
fn exit_handoff_leaves_private_routes_alone() {
    let routes = json!([
        {"name":"private","network":"10.0.0.0/8","selected":true},
        {"name":"dns","network":"*.example.net","selected":true},
        {"name":"primary","network":"0.0.0.0/0, ::/0","selected":true},
        {"name":"backup","network":"::/0","selected":false}
    ]);
    assert_eq!(other_exits(&routes, None), vec!["primary"]);
    assert!(other_exits(&routes, Some("primary")).is_empty());
    assert_eq!(other_exits(&routes, Some("backup")), vec!["primary"]);
    assert!(validate_route(&routes, "backup", true).is_ok());
    assert!(validate_route(&routes, "private", true).is_err());
    assert!(validate_route(&routes, "primary", false).is_err());
    assert!(validate_route(&routes, "gone", true).is_err());
}

#[test]
fn discovery_returns_only_preview_candidates() {
    let urls = [
        "https://a.example/pixiu.yaml",
        "https://b.example:8443/pixiu.yaml",
    ];
    let response = json!({"kind":"url","url":urls[0],"urls":[urls[0],urls[0],urls[1]]});
    assert_eq!(discovery(response).unwrap(), json!({"discovery":urls}));
    for kind in ["missing", "rejected", "transient", "url"] {
        assert!(discovery(json!({"kind":kind,"urls":["http://invalid"]})).is_err());
    }
}

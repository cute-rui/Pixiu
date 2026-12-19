use super::*;

fn updates(s: State) -> AnyElement {
    card()
        .p_3()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(brand())
                .child(
                    view()
                        .flex_1()
                        .gap_1()
                        .child(title("Pixiu"))
                        .child(note(pixiu_core::release::VERSION)),
                )
                .child(action("检查更新", false, move || {
                    s.call("check-release", "")
                })),
        )
        .child(dynamic(move || {
            let data = s.data.get();
            let update = data.get("release")?;
            Some(if let Some(url) = update["url"].as_str() {
                let url = url.to_owned();
                view()
                    .gap_2()
                    .child(line())
                    .child(title(format!("发现新版本 {}", shown(&update["version"]))))
                    .child(note(
                        if cfg!(all(target_os = "ios", not(target_abi = "sim"))) {
                            "下载未签名的 IPA 后，需自行签名安装。"
                        } else {
                            "从 GitHub 下载适用于此设备的安装包。"
                        },
                    ))
                    .child(action("下载更新", true, move || {
                        s.call("open-release", &url)
                    }))
            } else {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(icon("ok", TEAL, 17.))
                    .child(note("已是最新版本"))
            })
        }))
        .into_element()
}

fn management_server(s: State, current: &Value) -> AnyElement {
    // Mount the editor only after the active account has been read. A pending
    // request or an unreadable file must never offer to save a default URL.
    let Some(address) = current["address"].as_str().filter(|v| !v.trim().is_empty()) else {
        return if s.pending.get().is_some() {
            card().p_5().child(note("正在读取当前账户…")).into_element()
        } else {
            card()
                .p_5()
                .gap_3()
                .child(title("暂时无法读取管理服务器"))
                .child(note("请检查当前账户与 NetBird 服务。原有设置已保留。"))
                .child(action("重新读取", false, move || s.refresh()))
                .into_element()
        };
    };
    let panel = card().p_5().gap_4().child(
        current["account"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(|name| info("当前账户", name.to_owned())),
    );
    if current["managed"] == true {
        return panel
            .child(info("管理服务器", address.to_owned()))
            .child(note("此地址由管理员管理。"))
            .into_element();
    }
    let url = signal(address.to_owned());
    let key = signal(String::new());
    panel
        .child(form(url, "管理服务器", "https://", false))
        .child(form(key, "设置密钥", "留空使用浏览器登录", true))
        .child(note("更换服务器前请断开连接。设置密钥只用于本次注册。"))
        .child(action(
            if PHONE { "保存服务器" } else { "登录" },
            true,
            move || {
                let server = url.get_untracked();
                if s.connected() {
                    s.fail("请先断开内网连接");
                    return;
                }
                if !server.starts_with("https://") && !server.starts_with("http://") {
                    s.fail("请输入完整的服务器地址");
                    return;
                }
                s.submit("server", &json!([server, key.get_untracked()]).to_string());
                key.set(String::new());
            },
        ))
        .into_element()
}

pub fn page(s: State, p: Page) -> AnyElement {
    match p {
        Settings => view()
            .gap_4()
            .child(updates(s))
            .child(
                card()
                    .child(link(s, Profiles, "网络账户", "管理个人和工作网络"))
                    .child(line())
                    .child(link(
                        s,
                        Server,
                        "管理服务器",
                        "查看当前账户的服务器和登录方式",
                    ))
                    .child(line())
                    .child(link(s, Preferences, "连接偏好", "安全、网络与高级选项"))
                    .child(line())
                    .child(link(s, Wifi, "Wi-Fi 限制", "管理连接例外")),
            )
            .child(
                card()
                    .child(link(s, Activity, "活动连接", "查看流量与正在访问的地址"))
                    .child(line())
                    .child(link(s, Logs, "运行日志", "查看和筛选最近事件"))
                    .child(line())
                    .child(link(s, Diagnostics, "诊断", "查看服务状态和连接信息")),
            )
            .into_element(),
        Profiles => view()
            .gap_4()
            .child(dynamic(move || {
                let data = s.data.get();
                let items = data["profiles"].as_array().cloned().unwrap_or_default();
                card()
                    .child(items.is_empty().then(|| {
                        empty(
                            "user",
                            "尚无可用账户",
                            "请先设置管理服务器或启动 NetBird 服务。",
                        )
                    }))
                    .children(items.into_iter().map(|v| {
                        let name = shown(&v["name"]);
                        let id = shown(&v["id"]);
                        let active = v["active"] == true;
                        let status = if active {
                            "当前使用"
                        } else {
                            "切换或管理"
                        };
                        let detail = match v["address"].as_str().filter(|s| !s.is_empty()) {
                            Some(address) => format!("{status} · {address}"),
                            None => status.to_owned(),
                        };
                        view()
                            .child(link(s, Account(id, name.clone()), name, detail))
                            .child(line())
                    }))
            }))
            .child(
                card()
                    .child(link(s, AddProfile, "添加账户", "使用独立的网络配置"))
                    .child(line())
                    .child(link(s, Server, "登录网络", "使用浏览器或设置密钥")),
            )
            .child(
                (!cfg!(target_os = "ios"))
                    .then(|| action("延长会话", false, move || s.call("extend", ""))),
            )
            .into_element(),
        AddProfile => {
            let name = signal(String::new());
            card()
                .p_4()
                .gap_4()
                .child(form(name, "账户名称", "工作网络", false))
                .child(action("创建账户", true, move || {
                    s.submit("add-profile", &name.get_untracked())
                }))
                .into_element()
        }
        Account(id, name) => {
            let current = signal(name.clone());
            let key = signal(id);
            view()
                .gap_4()
                .child(
                    card()
                        .p_4()
                        .gap_4()
                        .child(title(name))
                        .child(action("切换至此账户", true, move || {
                            s.submit("switch-profile", &key.get_untracked())
                        }))
                        .child(form(current, "账户名称", "名称", false))
                        .child(action("重命名", false, move || {
                            s.submit(
                                "rename-profile",
                                &json!([key.get_untracked(), current.get_untracked()]).to_string(),
                            )
                        })),
                )
                .child(PHONE.then(|| {
                    action("退出登录", false, move || {
                        s.open(Confirm("logout-profile", key.get_untracked()))
                    })
                }))
                .child(action("移除账户", false, move || {
                    s.open(Confirm("remove-profile", key.get_untracked()))
                }))
                .into_element()
        }
        Server => dynamic(move || management_server(s, &s.data.get()["management"])).into_element(),
        Secret => {
            let key = signal(String::new());
            card()
                .p_5()
                .gap_4()
                .child(form(key, "预共享密钥", "输入网络管理员提供的密钥", true))
                .child(action("更新密钥", true, move || {
                    if key.get_untracked().is_empty() {
                        s.fail("请输入密钥")
                    } else {
                        s.submit("psk", &key.get_untracked());
                    }
                }))
                .child(action("移除预共享密钥", false, move || {
                    s.open(Confirm("psk", String::new()))
                }))
                .into_element()
        }
        Preferences => view()
            .gap_4()
            .child(dynamic(move || {
                let data = s.data.get();
                let prefs = &data["preferences"];
                if !prefs.is_object() {
                    return view().into_element();
                }
                let read_only = data["readOnly"] == true || !PHONE;
                let locked = &data["locked"];
                card()
                    .children(
                        [
                            ("auto", "停用自动连接"),
                            ("monitor", "监测网络变化"),
                            ("relay", "强制中继"),
                            ("onDemand", "按需连接"),
                            ("rosen", "Rosenpass 加密"),
                            ("permissive", "兼容未启用 Rosenpass 的设备"),
                            ("ipv6", "停用 IPv6"),
                            ("dns", "停用内网 DNS"),
                            ("firewall", "停用防火墙"),
                            ("inbound", "拦截入站连接"),
                            ("lan", "阻止局域网访问"),
                            ("clientRoutes", "停用客户端路由"),
                            ("serverRoutes", "停用服务端路由"),
                            ("ssh", "允许 SSH 服务"),
                            ("sftp", "允许 SFTP"),
                            ("jobs", "允许远程任务"),
                            ("trace", "详细跟踪日志"),
                        ]
                        .into_iter()
                        .filter_map(|(key, label)| {
                            let on = prefs[key].as_bool()?;
                            let state = if on { "已开启" } else { "未开启" };
                            if read_only || locked[key] == true {
                                return Some(
                                    view().child(setting_status(label, state)).child(line()),
                                );
                            }
                            Some(
                                view()
                                    .child(row("settings", label, state, switch(on), move || {
                                        s.call("toggle", key)
                                    }))
                                    .child(line()),
                            )
                        })
                        .collect::<Vec<_>>(),
                    )
                    .child(
                        (cfg!(target_os = "ios") && !read_only && locked["onDemand"] != true).then(
                            || {
                                view()
                                    .child(link(s, Demand, "按需规则", "Wi-Fi 与蜂窝网络"))
                                    .child(line())
                            },
                        ),
                    )
                    .child(prefs["hasPsk"].as_bool().map(|set| {
                        let state = if set { "已配置" } else { "未配置" };
                        if read_only || locked["psk"] == true {
                            setting_status("预共享密钥", state)
                        } else {
                            link(s, Secret, "预共享密钥", state)
                        }
                    }))
                    .into_element()
            }))
            .child(note(if PHONE {
                "部分选项由管理员控制。更改后请重新连接。"
            } else {
                "这里显示当前 NetBird 服务的生效设置，仅供查看。"
            }))
            .into_element(),
        Demand => demand(s),
        Apps => apps::list(s),
        SaveScene => apps::save(s),
        Wifi => wifi(s),
        Activity => activity(s),
        Logs => logs(s),
        Diagnostics => diagnostics(s),
        Advanced => advanced(s),
        Providers(_) => records(s),
        Confirm(op, arg) => confirm(s, op, arg),
        _ => unreachable!(),
    }
}

fn setting_status(label: &str, value: &str) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .p_4()
        .child(PHONE.then(|| icon("lock", MUTED, 16.)))
        .child(view().flex_1().child(title(label.to_owned())))
        .child(note(value.to_owned()))
        .into_element()
}

fn confirm(s: State, op: &'static str, arg: String) -> AnyElement {
    let message = match op {
        "apps-delete" => "删除此情景？当前分流设置会保留。",
        "remove-profile" => "移除后需要重新配置此账户。",
        "logout-profile" => "退出后需要重新登录此网络。",
        "restore" => "切换配置将替换当前节点和分流规则。",
        "drop-node" => "移除此节点后，使用它的连接将会中断。",
        "psk" => "移除密钥可能影响与其他设备的通信。",
        "remove-group" => "删除此规则组及其中的所有域名？",
        "rule" => "移除这条分流规则后，将按其余规则匹配。",
        "service" => "安装和启动 NetBird 系统服务需要管理员授权。系统可能会要求输入密码。",
        _ => "关闭此连接后，应用可能会重新连接。",
    };
    let summary = if op == "remove-group" {
        s.groups
            .with_untracked(|groups| {
                let group = groups.as_ref()?.0.get(arg.parse::<usize>().ok()?)?;
                Some(format!(
                    "{} · {} 个域名",
                    group.domains[0],
                    group.domains.len()
                ))
            })
            .unwrap_or_default()
    } else if op == "rule" {
        let index = arg.parse::<usize>().unwrap_or_default();
        Profile::parse(&s.profile.get_untracked())
            .ok()
            .and_then(|p| p.0["rules"][index].as_str().map(str::to_string))
            .unwrap_or_default()
    } else if matches!(op, "restore" | "drop-node" | "apps-delete") {
        arg.clone()
    } else {
        String::new()
    };
    card()
        .p_5()
        .gap_4()
        .child(title(message))
        .child((!summary.is_empty()).then(|| note(summary)))
        .child(choices(vec![
            action("取消", false, move || {
                s.back();
            }),
            action("确认", true, move || match op {
                "drop-node" => s.edit(true, |p| p.drop_node(&arg)),
                "remove-group" => {
                    local_rules::update(s, true, |groups| groups.change(arg.parse()?, "remove"))
                }
                "rule" => s.edit(true, |p| p.drop_rule(arg.parse()?)),
                _ => s.submit(op, &arg),
            }),
        ]))
        .into_element()
}
fn wifi(s: State) -> AnyElement {
    let name = signal(String::new());
    view()
        .gap_4()
        .child(
            card()
                .p_4()
                .gap_3()
                .child(form(
                    name,
                    "限制此 Wi-Fi 下的自动连接",
                    "输入 Wi-Fi 名称",
                    false,
                ))
                .child(action("添加网络", true, move || {
                    let mut networks = s.wifi.get_untracked();
                    let raw = name.get_untracked();
                    let n = raw.trim();
                    if n.is_empty() || networks.lines().any(|x| x == n) {
                        s.fail("请填写新的网络名称");
                        return;
                    }
                    if !networks.is_empty() {
                        networks.push('\n');
                    }
                    networks.push_str(n);
                    s.call("wifi", &networks);
                    name.set(String::new());
                })),
        )
        .child(dynamic(move || {
            let names = s.wifi.get();
            card().children(names.lines().filter(|x| !x.is_empty()).map(|n| {
                let key = n.to_owned();
                row(
                    "wifi",
                    n,
                    "点按移除",
                    icon("x", MUTED, 17.),
                    move || {
                        let list = s
                            .wifi
                            .get_untracked()
                            .lines()
                            .filter(|x| *x != key)
                            .collect::<Vec<_>>()
                            .join("\n");
                        s.call("wifi", &list);
                    },
                )
            }))
        }))
        .into_element()
}
fn activity(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(dynamic(move || {
            s.traffic.with(|v| {
                card()
                    .p_4()
                    .gap_1()
                    .child(info("已下载", bytes(&v["downloadTotal"])))
                    .child(info("已上传", bytes(&v["uploadTotal"])))
                    .child(info(
                        "活跃连接",
                        v["connections"].as_array().map_or(0, Vec::len).to_string(),
                    ))
            })
        }))
        .child(dynamic(move || {
            s.traffic.with(|v| {
                v["connections"]
                    .as_array()
                    .is_some_and(|x| x.len() > 5)
                    .then(|| field(s.query, "按域名或进程筛选", false))
            })
        }))
        .child(dynamic(move || {
            let q = s.query.get().to_lowercase();
            s.traffic.with(|v| {
                let items = v["connections"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|c| q.is_empty() || c.to_string().to_lowercase().contains(&q))
                    .take(150)
                    .map(|c| {
                        let m = &c["metadata"];
                        let host = m["host"]
                            .as_str()
                            .filter(|x| !x.is_empty())
                            .or_else(|| m["destinationIP"].as_str())
                            .unwrap_or("—");
                        let id = shown(&c["id"]);
                        let detail = format!(
                            "{}  ·  {}  ·  ↓ {}   ↑ {}",
                            shown(&c["rule"]),
                            shown(&c["chains"][0]),
                            bytes(&c["download"]),
                            bytes(&c["upload"])
                        );
                        view()
                            .child(row(
                                "link",
                                format!("{host}:{}", shown(&m["destinationPort"])),
                                detail,
                                icon("x", MUTED, 17.),
                                move || s.open(Confirm("close", id.clone())),
                            ))
                            .child(line())
                    })
                    .collect::<Vec<_>>();
                card()
                    .child(items.is_empty().then(|| {
                        empty(
                            "activity",
                            "暂无活动连接",
                            "经过公网出口的连接会显示在这里。",
                        )
                    }))
                    .children(items)
            })
        }))
        .child(card().child(link(s, Logs, "查看日志", "")))
        .into_element()
}
// Read severity from the header, never from the nested "error:" in a warning.
fn severity(line: &str) -> &'static str {
    for token in line.split_whitespace().take(3) {
        let token = token
            .strip_prefix("level=")
            .unwrap_or(token)
            .trim_matches(['[', ']', '"']);
        if token.eq_ignore_ascii_case("warn") || token.eq_ignore_ascii_case("warning") {
            return "warn";
        }
        for name in ["info", "error", "debug", "trace", "fatal"] {
            if token.eq_ignore_ascii_case(name) {
                return name;
            }
        }
    }
    ""
}

// Only collapse adjacent dial failures with the same route, source host,
// destination and cause. Never discard the underlying events.
fn dial_key(line: &str) -> Option<(&str, &str)> {
    if severity(line) != "warn" {
        return None;
    }
    let (_, tail) = line.split_once("[TCP] dial ")?;
    let (route, target) = tail.split_once(" --> ")?;
    let (src, port) = route.rsplit_once(':')?;
    port.parse::<u16>().ok()?;
    target.contains(" error: ").then_some((src, target))
}

fn visible_logs<'a>(matches: &[&'a str], collapse: bool) -> Vec<(&'a str, usize)> {
    let mut rows: Vec<(&str, usize)> = Vec::new();
    let mut previous = None;
    for &line in matches.iter().rev() {
        let key = if collapse { dial_key(line) } else { None };
        if key.is_some() && key == previous {
            rows.last_mut().unwrap().1 += 1;
        } else {
            if rows.len() == 101 {
                break;
            }
            rows.push((line, 1));
        }
        previous = key;
    }
    rows
}

fn debug_panel(s: State, filter: Signal<&'static str>) -> AnyElement {
    dynamic(move || {
        let state = s.debug.get();
        let active = state == "active";
        let stopped = state == "stopped";
        let detail = match state {
            "active" => "15 分钟后自动停止。复制前请检查隐私。",
            "stopped" => "已停止 · 可复制本次记录，清空后返回普通日志。",
            _ if ANDROID => "本机记录 15 分钟，包含应用、域名和 IP。",
            _ if cfg!(target_os = "ios") => "本机记录 15 分钟。普通 VPN 无法获取来源应用。",
            _ => "本机记录 15 分钟，包含域名和 IP。",
        };
        card()
            .child(row(
                "log",
                if active {
                    "调试中 · 点击停止"
                } else if stopped {
                    "重新开始调试"
                } else {
                    "调试模式"
                },
                detail,
                switch(active),
                move || s.call("debug", if active { "stop" } else { "start" }),
            ))
            .child(stopped.then(|| {
                view().p_2().child(action("清空调试日志", false, move || {
                    filter.set("all");
                    s.query.set(String::new());
                    s.call("debug", "clear")
                }))
            }))
    })
    .into_element()
}

fn matched_logs<'a>(log: &'a str, level: &str, query: &str) -> Vec<&'a str> {
    let query = query.trim().to_lowercase();
    log.lines()
        .filter(|line| {
            if line.trim().is_empty() {
                return false;
            }
            if level == "all" && query.is_empty() {
                return true;
            }
            (level == "all"
                || (level == "owner" && line.contains("[来源应用]"))
                || severity(line) == level
                || (level == "debug" && severity(line) == "trace"))
                && (query.is_empty() || line.to_lowercase().contains(&query))
        })
        .collect()
}

#[test]
fn copy_includes_all_matching_lines_in_time_order() {
    let lines = "INFO HTTP\nWARN Dns\nERROR dns\ninfo DNS\n".repeat(110);
    let result = matched_logs(&lines, "all", " DNS ");
    assert_eq!(result.len(), 330);
    assert_eq!(&result[..3], ["WARN Dns", "ERROR dns", "info DNS"]);
    assert_eq!(matched_logs(&lines, "warn", "dns"), vec!["WARN Dns"; 110]);
    assert!(matched_logs(&lines, "error", "http").is_empty());
}

fn logs(s: State) -> AnyElement {
    let filter = signal("all");
    view()
        .gap_3()
        .child(debug_panel(s, filter))
        .child(dynamic(move || {
            (filter.get() == "owner")
                .then(|| note("仅列出系统已识别的来源。可按应用名、包名或 UID 查找。"))
        }))
        .child(dynamic(move || {
            let pick = filter.get();
            let mut items: Vec<(&'static str, bool, Box<dyn Fn()>)> = vec![];
            for (label, key) in [
                ("全部", "all"),
                ("信息", "info"),
                ("警告", "warn"),
                ("错误", "error"),
            ] {
                items.push((label, pick == key, Box::new(move || filter.set(key))));
            }
            items.push((
                "调试",
                pick == "debug",
                Box::new(move || filter.set("debug")),
            ));
            if ANDROID && s.debug.get() != "off" {
                items.push((
                    "应用",
                    pick == "owner",
                    Box::new(move || filter.set("owner")),
                ));
            }
            view().test_id("log-filter").child(segment(items))
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(view().flex_1().child(field(s.query, "查找日志", false)))
                .child(action("复制日志", false, move || {
                    let level = filter.get_untracked();
                    let q = s.query.get_untracked();
                    let content = s
                        .output
                        .with_untracked(|log| matched_logs(log, level, &q).join("\n"));
                    if content.is_empty() {
                        s.fail("没有可复制的日志");
                    } else {
                        s.call("copy-logs", &content);
                    }
                })),
        )
        .child(dynamic(move || {
            let level = filter.get();
            let q = s.query.get();
            s.output.with(|log| {
                let matches = matched_logs(log, level, &q);
                let count = matches.len();
                let visible = visible_logs(&matches, s.debug.get() == "off");
                let more = visible.len() > 100;
                let rows = visible
                    .into_iter()
                    .take(100)
                    .map(|(l, n)| {
                        let color = match severity(l) {
                            "error" | "fatal" => RED,
                            "warn" => 0x996410,
                            _ => INK,
                        };
                        view()
                            .p_3()
                            .child(
                                text(if n > 1 {
                                    format!("同类警告 × {n}   ·   最新一条\n{l}")
                                } else {
                                    l.to_owned()
                                })
                                .selectable(true)
                                .text_size(px(13.))
                                .text_color(rgb(color)),
                            )
                            .child(line())
                    })
                    .collect::<Vec<_>>();
                card()
                    .child(more.then(|| {
                        view().p_3().child(note(format!(
                            "显示最新 100 行，复制全部 {count} 条匹配日志"
                        )))
                    }))
                    .child(
                        rows.is_empty()
                            .then(|| empty("log", "暂无日志", "事件会按时间倒序显示。")),
                    )
                    .children(rows)
            })
        }))
        .child(title("记录级别"))
        .child(dynamic(move || {
            let doc = Profile::parse(&s.profile.get()).ok();
            let selected = doc
                .as_ref()
                .and_then(|p| p.0["log-level"].as_str())
                .unwrap_or("info");
            choices(
                [
                    ("调试", "debug"),
                    ("信息", "info"),
                    ("警告", "warning"),
                    ("错误", "error"),
                    ("关闭", "silent"),
                ]
                .into_iter()
                .map(|(label, key)| {
                    action(label, selected == key, move || {
                        s.edit(false, |p| p.change("log-level", key))
                    })
                })
                .collect(),
            )
        }))
        .into_element()
}
fn advanced(s: State) -> AnyElement {
    let list = [
        ("规则顺序", "rules"),
        ("规则集", "rule-providers"),
        ("代理组", "proxy-groups"),
        ("代理集", "proxy-providers"),
        ("域名映射", "hosts"),
        ("流量嗅探", "sniffer"),
        ("DNS 策略", "dns"),
        ("TUN 参数", "tun"),
        ("完整配置", "yaml"),
    ];
    view()
        .gap_4()
        .child(
            card().children(
                list.into_iter()
                    .filter(|(_, key)| !PHONE || *key != "tun")
                    .map(|(name, key)| view().child(link(s, Editor(key), name, "")).child(line())),
            ),
        )
        .child((!PHONE).then(|| {
            card()
                .child(link(s, Providers("groups"), "代理组状态", ""))
                .child(line())
                .child(link(s, Providers("rule-providers"), "规则集状态", ""))
                .child(line())
                .child(link(s, Providers("proxy-providers"), "代理集状态", ""))
                .child(line())
                .child(link(s, Providers("rules"), "运行中的规则", ""))
        }))
        .into_element()
}
fn records(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(field(s.query, "按名称查找", false))
        .child(dynamic(move || {
            let data = s.data.get();
            let q = s.query.get().to_lowercase();
            let items = data["records"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v.to_string().to_lowercase().contains(&q))
                .take(200)
                .map(|v| {
                    view()
                        .p_4()
                        .gap_1()
                        .child(title(shown(&v["name"])))
                        .child(note(shown(&v["detail"])))
                        .child(line())
                })
                .collect::<Vec<_>>();
            card()
                .child(
                    items
                        .is_empty()
                        .then(|| empty("dns", "暂无匹配项", "请检查出口是否已启用。")),
                )
                .children(items)
        }))
        .into_element()
}
fn diagnostics(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(
            card()
                .p_5()
                .gap_2()
                .child(title("网络服务"))
                .child(line())
                .child(dynamic(move || {
                    let status = s.status.get();
                    view()
                        .child(info("NetBird", shown(&status["daemonStatus"])))
                        .child(info(
                            "Mihomo",
                            if s.running() {
                                "运行中"
                            } else {
                                "已停止"
                            },
                        ))
                        .child(info("本机地址", shown(&status["netbirdIp"])))
                })),
        )
        .child((!PHONE).then(|| {
            card()
                .child(link(
                    s,
                    Confirm("service", String::new()),
                    "安装或启动服务",
                    "启动随 Pixiu 提供的 NetBird 后台服务",
                ))
                .child(line())
                .child(row(
                    "folder",
                    "打开配置目录",
                    "",
                    icon("next", MUTED, 18.),
                    move || s.call("folder", ""),
                ))
        }))
        .child(choices(vec![
            action("连接详情", false, move || s.call("details", "")),
            action("清空显示", false, move || s.output.set(String::new())),
        ]))
        .child(
            text(move || s.output.get())
                .text_color(rgb(INK))
                .text_size(px(13.))
                .selectable(true),
        )
        .into_element()
}

fn demand(s: State) -> AnyElement {
    let ssid = signal(String::new());
    view()
        .gap_4()
        .child(title("蜂窝网络"))
        .child(dynamic(move || {
            let data = s.data.get();
            segment(
                [
                    ("总是连接", "always"),
                    ("断开", "never"),
                    ("保持现状", "doNothing"),
                ]
                .into_iter()
                .map(|(label, k)| {
                    (
                        label,
                        data["cellularPolicy"] == k,
                        Box::new(move || s.call("demand-cell", k)) as Box<dyn Fn()>,
                    )
                })
                .collect(),
            )
        }))
        .child(title("Wi-Fi"))
        .child(dynamic(move || {
            let data = s.data.get();
            card().children(
                [
                    ("总是连接", "always"),
                    ("仅在列表内连接", "onlyOn"),
                    ("列表内不连接", "exceptOn"),
                    ("断开", "never"),
                    ("保持现状", "doNothing"),
                ]
                .into_iter()
                .map(|(label, k)| {
                    row(
                        "wifi",
                        label,
                        "",
                        if data["wifiPolicy"] == k {
                            icon("ok", TEAL, 18.)
                        } else {
                            view().into_element()
                        },
                        move || s.call("demand-wifi", k),
                    )
                }),
            )
        }))
        .child(dynamic(move || {
            let data = s.data.get();
            (data["wifiPolicy"] == "onlyOn" || data["wifiPolicy"] == "exceptOn").then(|| {
                card()
                    .p_4()
                    .gap_3()
                    .child(field(ssid, "Wi-Fi 名称", false))
                    .child(action("加入列表", true, move || {
                        let v = ssid.get_untracked();
                        if !v.trim().is_empty() {
                            s.call("demand-add", v.trim());
                            ssid.set(String::new());
                        }
                    }))
                    .children(data["ssids"].as_array().into_iter().flatten().map(|v| {
                        let name = shown(v);
                        row(
                            "wifi",
                            name.clone(),
                            "点按移除",
                            icon("x", MUTED, 17.),
                            move || s.call("demand-drop", &name),
                        )
                    }))
            })
        }))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    #[component]
    fn ServerWindow() -> impl IntoElement {
        app_window().id("main").content(|| {
            let s = State::new();
            provide_context(s);
            view()
                .child(page(s, Server))
                .child(action("加载账户", false, move || {
                    s.data.set(
                        json!({"management":{"address":"https://work.example.org:8443",
                    "account":"Work", "managed":true}}),
                    );
                }))
        })
    }

    #[test]
    fn server_load_failure_and_managed_address_never_offer_a_default_login() {
        let mut app = Headless::start(EngineConfig::new(Root::of::<ServerWindow>())).unwrap();
        app.wait_for("暂时无法读取管理服务器").unwrap();
        assert_eq!(app.screen().count("role:button[登录]").unwrap(), 0);
        app.press("role:button[加载账户]").unwrap();
        app.wait_for("text:https://work.example.org:8443").unwrap();
        app.wait_for("此地址由管理员管理。").unwrap();
        assert_eq!(app.screen().count("role:button[登录]").unwrap(), 0);
    }

    #[component]
    fn LogWindow() -> impl IntoElement {
        app_window().id("main").content(|| {
            let s = State::new();
            provide_context(s);
            s.page.set(Logs);
            s.output.set("info online\nWARN first\nwarn second".into());
            view().child(logs(s)).child(text(move || s.message.get()))
        })
    }

    #[test]
    fn copy_button_writes_filtered_logs_to_the_clipboard() {
        let mut app = Headless::start(EngineConfig::new(Root::of::<LogWindow>())).unwrap();
        app.wait_for("复制日志").unwrap();
        app.press("id:log-filter >> role:button[警告]").unwrap();
        app.press("role:button[复制日志]").unwrap();
        app.wait_for("已复制日志").unwrap();
        assert_eq!(app.screen().clipboard(), Some("WARN first\nwarn second"));
    }
}

#[test]
fn retries_are_grouped_only_for_display_and_keep_their_severity() {
    let raw = "11:40:46.129Z warning [TCP] dial DIRECT (match RuleSet/lan_ip) 100.64.3.17:49226 --> 192.168.0.1:7 error: connect: connection refused";
    let second = raw.replace("49226", "49236");
    let other = raw.replace(":7 ", ":443 ");
    let log = format!("{raw}\n{second}\n{other}\nerror failure");
    let warnings = matched_logs(&log, "warn", "");
    assert_eq!(
        visible_logs(&warnings, true),
        vec![(other.as_str(), 1), (second.as_str(), 2)]
    );
    assert_eq!(visible_logs(&warnings, false).len(), 3);
    assert_eq!(matched_logs(&log, "error", ""), vec!["error failure"]);
    assert_eq!(
        matched_logs(&log, "all", "49226"),
        vec![raw, other.as_str()]
    );
    assert_eq!(matched_logs(&log, "all", "49236"), vec![second.as_str()]);
    assert_eq!(
        matched_logs(&log, "all", "192.168.0.1:7"),
        vec![raw, second.as_str()]
    );
    assert_eq!(
        severity("time=now level=warning msg=\"error: timeout\""),
        "warn"
    );
}

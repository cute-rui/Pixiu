use super::*;

pub fn page(s: State, p: Page) -> AnyElement {
    match p {
        Settings => view()
            .gap_4()
            .child(
                card()
                    .child(link(s, Profiles, "网络账户", "管理个人和工作网络"))
                    .child(line())
                    .child(link(s, Server, "管理服务器", "连接到自建的 NetBird 服务"))
                    .child(PHONE.then(|| {
                        view().child(line()).child(link(
                            s,
                            Preferences,
                            "连接偏好",
                            "安全、网络与高级选项",
                        ))
                    }))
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
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .child(brand())
                    .child(title("Pixiu"))
                    .child(note(env!("CARGO_PKG_VERSION"))),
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
                        view()
                            .child(link(
                                s,
                                Account(id, name.clone()),
                                name,
                                if active {
                                    "当前使用"
                                } else {
                                    "切换或管理"
                                },
                            ))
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
        Server => {
            let url = signal("https://api.netbird.io:443".to_string());
            let key = signal(String::new());
            card()
                .p_5()
                .gap_4()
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
                card()
                    .children(
                        [
                            ("relay", "强制中继"),
                            ("onDemand", "按需连接"),
                            ("rosen", "Rosenpass 加密"),
                            ("permissive", "兼容未启用 Rosenpass 的设备"),
                            ("ipv6", "停用 IPv6"),
                            ("dns", "停用内网 DNS"),
                            ("inbound", "拦截入站连接"),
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
                            Some(
                                view()
                                    .child(row("settings", label, "", switch(on), move || {
                                        s.call("toggle", key)
                                    }))
                                    .child(line()),
                            )
                        })
                        .collect::<Vec<_>>(),
                    )
                    .child(cfg!(target_os = "ios").then(|| {
                        view()
                            .child(link(s, Demand, "按需规则", "Wi-Fi 与蜂窝网络"))
                            .child(line())
                    }))
                    .child(link(s, Secret, "预共享密钥", "修改或移除"))
            }))
            .child(note("部分选项由管理员控制。更改后请重新连接。"))
            .into_element(),
        Demand => demand(s),
        Apps => apps(s),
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

fn confirm(s: State, op: &'static str, arg: String) -> AnyElement {
    let message = match op {
        "remove-profile" => "移除后需要重新配置此账户。",
        "logout-profile" => "退出后需要重新登录此网络。",
        "restore" => "切换配置将替换当前节点和分流规则。",
        "drop-node" => "移除此节点后，使用它的连接将会中断。",
        "psk" => "移除密钥可能影响与其他设备的通信。",
        "rule" => "移除这条分流规则后，将按其余规则匹配。",
        "service" => "安装和启动 NetBird 系统服务需要管理员授权。系统可能会要求输入密码。",
        _ => "关闭此连接后，应用可能会重新连接。",
    };
    let summary = if op == "rule" {
        let index = arg.parse::<usize>().unwrap_or_default();
        Profile::parse(&s.profile.get_untracked())
            .ok()
            .and_then(|p| p.0["rules"][index].as_str().map(str::to_string))
            .unwrap_or_default()
    } else if matches!(op, "restore" | "drop-node") {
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
fn apps(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(dynamic(move || {
            let v = s.data.get();
            segment(vec![
                (
                    "全部",
                    v["mode"] == "OFF",
                    Box::new(move || s.call("apps-mode", "OFF")),
                ),
                (
                    "排除",
                    v["mode"] == "EXCLUDE",
                    Box::new(move || s.call("apps-mode", "EXCLUDE")),
                ),
                (
                    "仅包含",
                    v["mode"] == "INCLUDE",
                    Box::new(move || s.call("apps-mode", "INCLUDE")),
                ),
            ])
        }))
        .child(field(s.query, "搜索应用", false))
        .child(dynamic(move || {
            let v = s.data.get();
            let q = s.query.get().to_lowercase();
            if v["mode"] == "OFF" {
                return empty("computer", "全部应用", "切换到排除或仅包含模式以选择应用。");
            }
            card()
                .children(
                    v["apps"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|a| a.to_string().to_lowercase().contains(&q))
                        .map(|app| {
                            let id = shown(&app["id"]);
                            row(
                                "computer",
                                shown(&app["name"]),
                                id.clone(),
                                switch(app["selected"] == true),
                                move || s.call("apps-toggle", &id),
                            )
                        }),
                )
                .into_element()
        }))
        .into_element()
}
fn activity(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(dynamic(move || {
            let v = s.traffic.get();
            card()
                .p_4()
                .gap_1()
                .child(info("已下载", bytes(&v["downloadTotal"])))
                .child(info("已上传", bytes(&v["uploadTotal"])))
                .child(info(
                    "活跃连接",
                    v["connections"].as_array().map_or(0, Vec::len).to_string(),
                ))
        }))
        .child(dynamic(move || {
            let v = s.traffic.get();
            v["connections"]
                .as_array()
                .is_some_and(|x| x.len() > 5)
                .then(|| field(s.query, "按域名或进程筛选", false))
        }))
        .child(dynamic(move || {
            let q = s.query.get().to_lowercase();
            let v = s.traffic.get();
            let items = v["connections"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c.to_string().to_lowercase().contains(&q))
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
        }))
        .child(card().child(link(s, Logs, "查看日志", "")))
        .into_element()
}
fn logs(s: State) -> AnyElement {
    let filter = signal("all");
    view()
        .gap_4()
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
            segment(items)
        }))
        .child(field(s.query, "查找日志", false))
        .child(dynamic(move || {
            let level = filter.get();
            let q = s.query.get().to_lowercase();
            let log = s.output.get();
            let rows = log
                .lines()
                .rev()
                .filter(|line| {
                    let lower = line.to_lowercase();
                    lower.contains(&q) && (level == "all" || lower.contains(level))
                })
                .take(100)
                .map(|l| {
                    let lower = l.to_lowercase();
                    let color = if lower.contains("error") {
                        RED
                    } else if lower.contains("warn") {
                        0x996410
                    } else {
                        INK
                    };
                    view()
                        .p_3()
                        .child(
                            text(l.to_owned())
                                .selectable(true)
                                .text_size(px(13.))
                                .text_color(rgb(color)),
                        )
                        .child(line())
                })
                .collect::<Vec<_>>();
            card()
                .child(
                    rows.is_empty()
                        .then(|| empty("log", "暂无日志", "事件会按时间倒序显示。")),
                )
                .children(rows)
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

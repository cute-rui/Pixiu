use super::*;

fn status_label(raw: &Value) -> &str {
    match raw.as_str().unwrap_or_default() {
        "Connected" | "connected" | "已连接" => "已连接",
        "Connecting" | "Connecting..." | "connecting" | "连接中" => "正在连接",
        "Reconnecting" | "Reconnecting..." | "重连中" => "正在重连",
        "Disconnecting" | "Disconnecting..." | "断开中" => "正在断开",
        "已断开" => "已断开",
        "NeedsLogin" | "LoginFailed" | "需要登录" => "需要登录",
        "Offline" | "No network" | "网络不可用" => "网络不可用",
        "等待登录" => "等待登录",
        "Idle" | "idle" => "空闲",
        _ => "未连接",
    }
}
fn hero(s: State) -> AnyElement {
    view()
        .bg(rgb(0x122f31))
        .rounded(px(20.))
        .overflow_hidden()
        .child(landscape())
        .child(
            view()
                .items_start()
                .gap_3()
                .p_5()
                .style_when(wide, |v| v.px_8().py_7())
                .style_when(compact, |v| v.py_3().px_4().gap_2())
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .items_center()
                        .child(icon("lock", MINT, 17.))
                        .child(
                            text("NetBird 内网")
                                .text_color(rgb(MINT))
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(14.)),
                        ),
                )
                .child(
                    view()
                        .gap_1()
                        .child(
                            text(move || {
                                if s.stopping.get() {
                                    "正在断开".to_owned()
                                } else {
                                    s.status
                                        .with(|v| status_label(&v["daemonStatus"]).to_owned())
                                }
                            })
                            .text_size(px(30.))
                            .style_when(wide, |v| v.text_size(px(34.)))
                            .text_color(rgb(WHITE))
                            .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            text(move || {
                                s.status.with(|v| {
                                    if s.connected() {
                                        shown(&v["netbirdIp"])
                                    } else {
                                        match status_label(&v["daemonStatus"]) {
                                            "正在重连" => "正在恢复 NetBird 连接",
                                            "网络不可用" if PHONE => "网络恢复后将自动重试",
                                            "需要登录" => "请重新登录 NetBird",
                                            _ if v["daemonStatus"] == "不可用" => "请先启动 NetBird 服务",
                                            _ => "连接后可访问内网设备",
                                        }
                                        .into()
                                    }
                                })
                            })
                            .text_size(px(13.))
                            .text_color(rgb(0xd5e9e3))
                            .selectable(true),
                        ),
                )
                .child(dynamic(move || {
                    let daemon = s.status.with(|st| st["daemonStatus"].clone());
                    let pending = s.pending.get();
                    let stopping = s.stopping.get();
                    let busy = stopping || matches!(pending, Some("up" | "down"));
                    let status = status_label(&daemon);
                    let connecting = matches!(status, "正在连接" | "正在重连" | "正在断开");
                    let disconnect = s.connected()
                        || matches!(status, "正在连接" | "正在重连" | "等待登录")
                        || (PHONE && status == "网络不可用");
                    let label = if stopping {
                        "正在断开"
                    } else if pending == Some("up") {
                        "正在连接"
                    } else if pending == Some("down") || status == "正在断开" {
                        "正在断开"
                    } else if disconnect {
                        "断开连接"
                    } else if daemon == "不可用" {
                        "设置服务"
                    } else {
                        "连接网络"
                    };
                    button()
                        .busy(busy || status == "正在断开")
                        .disabled(busy || status == "正在断开")
                        .accessibility_label(label)
                        .flex_row()
                        .gap_2()
                        .items_center()
                        .px_5()
                        .py_3()
                        .rounded(px(24.))
                        .bg(rgb(if disconnect { WHITE } else { MINT }))
                        .hover(|v| v.opacity(0.9))
                        .active(|v| v.opacity(0.7))
                        .on_press(move || {
                            if disconnect {
                                s.call("down", "")
                            } else if daemon == "不可用" {
                                s.open(Diagnostics)
                            } else {
                                s.call("up", "")
                            }
                        })
                        .child(if busy || connecting {
                            spinner(INK)
                        } else {
                            icon(
                                if label == "设置服务" {
                                    "settings"
                                } else {
                                    "power"
                                },
                                INK,
                                18.,
                            )
                        })
                        .child(
                            text(label)
                                .text_color(rgb(INK))
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(15.)),
                        )
                })),
        )
        .into_element()
}

fn stat(key: &str, label: &str, value: String) -> AnyElement {
    view()
        .flex_1()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(icon(key, TEAL, 15.))
                .child(note(label)),
        )
        .child(
            text(value)
                .text_size(px(18.))
                .text_color(rgb(INK))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1),
        )
        .into_element()
}
fn pill(on: bool, caption: &str) -> AnyElement {
    view()
        .bg(rgb(if on { SOFT } else { PAPER }))
        .px_2()
        .py_1()
        .rounded(px(7.))
        .child(
            text(caption.to_owned())
                .text_size(px(12.))
                .text_color(rgb(if on { TEAL } else { MUTED })),
        )
        .into_element()
}
pub fn home(s: State) -> AnyElement {
    view()
        .gap_4()
        .style_when(wide, |v| v.gap_5())
        .style_when(compact, |v| v.gap_2())
        .child(hero(s))
        .child(
            view()
                .gap_3()
                .style_when(wide, |v| v.flex_row().gap_4())
                .style_when(compact, |v| v.gap_2())
                .child(dynamic(move || {
                    let selected = s.selected.get();
                    let running = s.running();
                    let route = s.netbird_exit();
                    let notice = s
                        .status
                        .with(|v| v["exitNotice"].as_str().unwrap_or_default().to_owned());
                    let heading = if let Some(name) = &route {
                        name.clone()
                    } else if !running {
                        "公网出口".to_owned()
                    } else if selected.is_empty() {
                        "Mihomo".into()
                    } else {
                        selected
                    };
                    let sub = if route.is_some() {
                        "NetBird 出口"
                    } else if !notice.is_empty() {
                        &notice
                    } else if running {
                        "Mihomo 正在运行"
                    } else if PHONE {
                        "选择节点以启用出口"
                    } else {
                        "Mihomo 已停止"
                    };
                    card()
                        .style_when(wide, |v| v.flex_1())
                        .child(link(s, Nodes, heading, sub))
                }))
                .child(dynamic(move || {
                    let (count, online) = s.status.with(|raw| {
                        let peers = &raw["peers"];
                        if let Some(rows) = peers["details"].as_array() {
                            (
                                rows.len(),
                                rows.iter()
                                    .filter(|v| status_label(&v["status"]) == "已连接")
                                    .count(),
                            )
                        } else {
                            (
                                peers["count"].as_u64().unwrap_or(0) as usize,
                                peers["online"].as_u64().unwrap_or(0) as usize,
                            )
                        }
                    });
                    let sub = if count == 0 {
                        "查看设备与路由".to_string()
                    } else {
                        format!("{online} 台在线，共 {count} 台")
                    };
                    card()
                        .style_when(wide, |v| v.flex_1())
                        .child(link(s, Devices, "内网设备", sub))
                })),
        )
        .child(
            card().child(
                button()
                    .w(relative(1.))
                    .p_4()
                    .gap_4()
                    .style_when(compact, |v| v.p_3().gap_2())
                    .items_start()
                    .on_press(move || s.open(Activity))
                    .active(|v| v.opacity(0.7))
                    .child(
                        view()
                            .w(relative(1.))
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .child(title("出口流量"))
                            .child(
                                view()
                                    .flex_row()
                                    .gap_1()
                                    .items_center()
                                    .child(note("查看连接"))
                                    .child(icon("next", MUTED, 15.)),
                            ),
                    )
                    .child(dynamic(move || {
                        let v = s.traffic.get();
                        view()
                            .w(relative(1.))
                            .flex_row()
                            .gap_2()
                            .child(stat("down", "下载", bytes(&v["downloadTotal"])))
                            .child(stat("up", "上传", bytes(&v["uploadTotal"])))
                            .child(stat(
                                "activity",
                                "活跃连接",
                                v["count"].as_u64().unwrap_or(0).to_string(),
                            ))
                    })),
            ),
        )
        .child(resources::panel())
        .child(card().child(dynamic(move || {
            let doc = s.profile.with(|raw| Profile::parse(raw).ok());
            let mode = match doc.as_ref().and_then(|p| p.0["mode"].as_str()) {
                Some("global") => "全局代理",
                Some("direct") => "全部直连",
                _ => "规则分流",
            };
            let dns = doc
                .as_ref()
                .and_then(|p| p.0["dns"]["nameserver"][0].as_str())
                .unwrap_or("系统默认");
            link(s, Policy, mode, format!("DNS  ·  {dns}"))
        })))
        .into_element()
}

fn sections(s: State, devices: bool) -> AnyElement {
    segment(vec![
        ("设备", devices, Box::new(move || s.root(Devices))),
        ("路由", !devices, Box::new(move || s.root(Routes))),
    ])
}

pub fn devices(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(sections(s, true))
        .child(card().child(dynamic(move || {
            s.status.with(|v| {
                row(
                    "computer",
                    v["fqdn"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .unwrap_or("此设备"),
                    if s.connected() {
                        shown(&v["netbirdIp"])
                    } else {
                        "尚未加入网络".into()
                    },
                    pill(s.connected(), "本机"),
                    move || s.open(Profiles),
                )
            })
        })))
        .child(dynamic(move || {
            let no_peers = s
                .status
                .with(|v| v["peers"]["details"].as_array().is_none_or(Vec::is_empty));
            if no_peers {
                if s.pending.get() == Some("status") {
                    return card().p_5().child(note("正在读取设备…")).into_element();
                }
                return card()
                    .child(empty(
                        "mesh",
                        "暂无其他设备",
                        "连接内网后，这里会显示可访问的设备。",
                    ))
                    .child(line())
                    .child(link(s, Profiles, "网络账户", "登录或切换网络"))
                    .into_element();
            }
            view()
                .gap_3()
                .child(field(s.query, "搜索设备名称或地址", false))
                .child(dynamic(move || {
                    let q = s.query.get().to_lowercase();
                    s.status.with(|status| {
                        card().children(
                            status["peers"]["details"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|p| {
                                    q.is_empty() || p.to_string().to_lowercase().contains(&q)
                                })
                                .map(|p| {
                                    let ip = shown(&p["netbirdIp"]);
                                    let name = shown(&p["fqdn"]);
                                    let label = status_label(&p["status"]);
                                    view()
                                        .child(row(
                                            "computer",
                                            name,
                                            ip.clone(),
                                            pill(label == "已连接", label),
                                            move || s.open(Peer(ip.clone())),
                                        ))
                                        .child(line())
                                }),
                        )
                    })
                }))
                .into_element()
        }))
        .into_element()
}
pub fn peer(s: State, id: &str) -> AnyElement {
    let id = id.to_owned();
    dynamic(move || {
        s.status.with(|status| {
            let p = status["peers"]["details"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| shown(&p["netbirdIp"]) == id);
            let Some(p) = p else {
                return empty("computer", "设备已离线", "返回设备列表查看其他设备。");
            };
            card()
                .p_5()
                .gap_2()
                .child(title(shown(&p["fqdn"])))
                .child(line())
                .child(info("地址", id.clone()))
                .child(info("IPv6", shown(&p["netbirdIpv6"])))
                .child(info("连接状态", status_label(&p["status"])))
                .child(info("传输路径", shown(&p["connectionType"])))
                .child(info("延迟", shown(&p["latency"])))
                .child(info("已接收", bytes(&p["transferReceived"])))
                .child(info("已发送", bytes(&p["transferSent"])))
                .child(info("最后握手", shown(&p["lastWireguardHandshake"])))
                .child(ANDROID.then(|| link(s, Ssh(id.clone()), "SSH 终端", "通过 NetBird 连接")))
                .into_element()
        })
    })
    .into_element()
}
pub fn routes(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(sections(s, false))
        .child(card().child(row(
            "world",
            "NetBird 出口",
            "在出口页切换默认路由",
            icon("next", MUTED, 17.),
            move || {
                s.open(Nodes);
                s.netbird_tab.set(true);
            },
        )))
        .child(dynamic(move || {
            let data = s.routes.get();
            let routes: Vec<_> = data
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| !port::is_exit(r))
                .collect();
            card()
                .child(routes.is_empty().then(|| {
                    empty(
                        "route",
                        "暂无可选路由",
                        "连接内网后，可在此选择管理员分配的网段。",
                    )
                }))
                .children(routes.iter().map(|r| {
                    let name = shown(&r["name"]);
                    let active = r["selected"].as_bool().unwrap_or(false);
                    view()
                        .child(row(
                            "route",
                            name.clone(),
                            shown(&r["network"]),
                            switch(active),
                            move || {
                                s.call(
                                    if active {
                                        "deselect-route"
                                    } else {
                                        "select-route"
                                    },
                                    &name,
                                )
                            },
                        ))
                        .child(line())
                }))
        }))
        .into_element()
}

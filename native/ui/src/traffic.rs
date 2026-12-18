use super::*;

pub fn page(s: State, page: Page) -> AnyElement {
    match page {
        Nodes => nodes(s),
        AddNode(name) => node_form(s, name),
        Import => view()
            .gap_4()
            .child(
                card()
                    .p_5()
                    .gap_4()
                    .child(form(s.url, "订阅地址", "https://", true))
                    .child(note("导入会替换当前节点和分流规则。请只使用可信的订阅。"))
                    .child(action("导入并应用", true, move || {
                        s.submit("subscribe", &s.url.get_untracked())
                    }))
                    .child((!PHONE).then(|| {
                        action("从管理服务器发现", false, move || {
                            s.call("discover", "")
                        })
                    })),
            )
            .child(card().child(link(s, Editor("yaml"), "粘贴配置", "使用已有的 YAML 配置")))
            .into_element(),
        Policy => policy(s),
        Dns => dns(s),
        NewRule => new_rule(s),
        Editor(key) => editor(s, key),
        Saved => saved(s),
        SaveAs => {
            let name = signal(String::new());
            card()
                .p_5()
                .gap_4()
                .child(form(name, "配置名称", "例如  公司", false))
                .child(action("另存当前配置", true, move || {
                    s.submit("save-profile", &name.get_untracked())
                }))
                .into_element()
        }
        _ => unreachable!(),
    }
}
fn nodes(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(card().child(dynamic(move || {
            let active = s.running();
            let name = s.selected.get();
            row(
                "world",
                if active {
                    "出口已启用"
                } else {
                    "出口已停用"
                },
                if active {
                    if name.is_empty() {
                        "按规则选择".into()
                    } else {
                        name
                    }
                } else if PHONE {
                    "连接内网后点选下方节点".into()
                } else {
                    "启用后按当前配置转发".into()
                },
                switch(active),
                move || {
                    if PHONE {
                        if active {
                            s.call("clear", "");
                        } else if !s.connected() {
                            s.open(Home)
                        } else {
                            s.fail("请选择下方节点以启用出口");
                        }
                    } else {
                        s.call(if active { "stop" } else { "start" }, "");
                    }
                },
            )
        })))
        .child(
            card()
                .child(link(s, Import, "导入订阅", "从地址或 YAML 载入"))
                .child((!PHONE).then(|| {
                    view()
                        .child(line())
                        .child(link(s, Saved, "本地配置", "保存和切换配置"))
                })),
        )
        .child(dynamic(move || {
            let list = Profile::parse(&s.profile.get())
                .map(|p| p.nodes())
                .unwrap_or(json!([]));
            let entries = list.as_array().cloned().unwrap_or_default();
            let selected = s.selected.get();
            if entries.is_empty() {
                return card()
                    .child(empty(
                        "nodes",
                        "还没有节点",
                        "添加 Shadowsocks、SOCKS5 或 HTTP 节点。",
                    ))
                    .child(
                        view()
                            .px_4()
                            .pb_4()
                            .child(action("添加节点", true, move || {
                                s.open(AddNode(String::new()))
                            })),
                    )
                    .into_element();
            }
            view()
                .gap_3()
                .child(title(format!("可用节点   {}", entries.len())))
                .child((entries.len() > 6).then(|| field(s.query, "按名称或地址搜索", false)))
                .child(dynamic(move || {
                    let query = s.query.get().to_lowercase();
                    card().children(
                        entries
                            .iter()
                            .filter(|n| n.to_string().to_lowercase().contains(&query))
                            .map(|n| {
                                let name = shown(&n["name"]);
                                let active = name == selected;
                                let edit = name.clone();
                                let desc = format!(
                                    "{}   ·   {}:{}",
                                    shown(&n["type"]).to_uppercase(),
                                    shown(&n["server"]),
                                    shown(&n["port"])
                                );
                                view()
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .pr_3()
                                            .child(view().flex_1().child(row(
                                                "nodes",
                                                name.clone(),
                                                desc,
                                                if active {
                                                    icon("ok", TEAL, 20.)
                                                } else {
                                                    view().into_element()
                                                },
                                                move || {
                                                    if PHONE && !s.connected() {
                                                        s.fail("请先在总览连接内网");
                                                    } else {
                                                        s.call("select", &name)
                                                    }
                                                },
                                            )))
                                            .child(glyph("settings", "编辑节点", move || {
                                                s.open(AddNode(edit.clone()))
                                            })),
                                    )
                                    .child(line())
                            }),
                    )
                }))
                .into_element()
        }))
        .into_element()
}
fn node_form(s: State, existing: String) -> AnyElement {
    let doc = Profile::parse(&s.profile.get_untracked()).ok();
    let item = doc.as_ref().and_then(|p| {
        p.0["proxies"]
            .as_sequence()?
            .iter()
            .find(|n| n["name"].as_str() == Some(existing.as_str()))
    });
    let val = |k: &str| {
        item.and_then(|n| n[k].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let addr = if let Some(n) = item {
        let host = val("server");
        let port = n["port"].as_u64().unwrap_or(0);
        if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        }
    } else {
        String::new()
    };
    let edit = !existing.is_empty();
    let kind = signal(if edit { val("type") } else { "ss".into() });
    let name = signal(existing.clone());
    let addr = signal(addr);
    let user = signal(val("username"));
    let pass = signal(String::new());
    let cipher = signal(if edit {
        val("cipher")
    } else {
        "aes-128-gcm".into()
    });
    view()
        .gap_4()
        .child(if edit {
            title(format!("{}  ·  {}", existing, val("type").to_uppercase()))
        } else {
            dynamic(move || {
                segment(vec![
                    (
                        "SS",
                        kind.get() == "ss",
                        Box::new(move || kind.set("ss".into())),
                    ),
                    (
                        "SOCKS5",
                        kind.get() == "socks5",
                        Box::new(move || kind.set("socks5".into())),
                    ),
                    (
                        "HTTP",
                        kind.get() == "http",
                        Box::new(move || kind.set("http".into())),
                    ),
                ])
            })
            .into_element()
        })
        .child(
            card()
                .p_5()
                .gap_4()
                .child((!edit).then(|| form(name, "节点名称", "例如  东京", false)))
                .child(form(addr, "服务器与端口", "example.com:1080", false))
                .child(dynamic(move || {
                    if kind.get() == "ss" {
                        form(cipher, "加密方式", "aes-128-gcm", false)
                    } else {
                        form(user, "用户名", "可选", false)
                    }
                }))
                .child(form(
                    pass,
                    "密码",
                    if edit {
                        "留空保留原密码"
                    } else {
                        "输入密码"
                    },
                    true,
                ))
                .child(action("保存节点", true, move || {
                    let k = kind.get_untracked();
                    let account = if k == "ss" {
                        cipher.get_untracked()
                    } else {
                        user.get_untracked()
                    };
                    s.edit(true, |p| {
                        if edit {
                            p.update_node(
                                &name.get_untracked(),
                                &addr.get_untracked(),
                                &account,
                                &pass.get_untracked(),
                            )
                        } else {
                            p.add(
                                &k,
                                &name.get_untracked(),
                                &addr.get_untracked(),
                                &account,
                                &pass.get_untracked(),
                            )
                        }
                    })
                })),
        )
        .child(edit.then(|| {
            action("移除节点", false, move || {
                s.open(Confirm("drop-node", existing.clone()))
            })
        }))
        .into_element()
}
fn saved(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(action("另存当前配置", true, move || s.open(SaveAs)))
        .child(dynamic(move || {
            let data = s.data.get();
            card().children(data["saved"].as_array().into_iter().flatten().map(|i| {
                let name = shown(i);
                row(
                    "folder",
                    name.clone(),
                    "切换至此配置",
                    icon("next", MUTED, 18.),
                    move || s.open(Confirm("restore", name.clone())),
                )
            }))
        }))
        .into_element()
}
fn policy(s: State) -> AnyElement {
    view()
        .gap_4()
        .child(title("转发模式"))
        .child(dynamic(move || {
            let p = Profile::parse(&s.profile.get()).ok();
            let mode = p
                .as_ref()
                .and_then(|p| p.0["mode"].as_str())
                .unwrap_or("rule");
            segment(vec![
                (
                    "规则",
                    mode == "rule",
                    Box::new(move || s.edit(false, |p| p.change("mode", "rule"))),
                ),
                (
                    "全局",
                    mode == "global",
                    Box::new(move || s.edit(false, |p| p.change("mode", "global"))),
                ),
                (
                    "直连",
                    mode == "direct",
                    Box::new(move || s.edit(false, |p| p.change("mode", "direct"))),
                ),
            ])
        }))
        .child(
            card()
                .child(dynamic(move || {
                    let p = Profile::parse(&s.profile.get()).ok();
                    let value = p
                        .as_ref()
                        .and_then(|p| p.0["dns"]["nameserver"][0].as_str())
                        .unwrap_or("系统默认");
                    link(s, Dns, "DNS 解析", value)
                }))
                .child(ANDROID.then(|| {
                    view().child(line()).child(link(
                        s,
                        Apps,
                        "应用分流",
                        "按应用选择 VPN，快速切换情景",
                    ))
                }))
                .child((!PHONE).then(|| {
                    view().child(line()).child(dynamic(move || {
                        let enabled = Profile::parse(&s.profile.get())
                            .ok()
                            .and_then(|p| p.0["tun"]["enable"].as_bool())
                            .unwrap_or(false);
                        row(
                            "lock",
                            "TUN 模式",
                            "接管系统流量，需要网络管理权限",
                            switch(enabled),
                            move || s.edit(false, |p| p.toggle_tun(!enabled)),
                        )
                    }))
                }))
                .child(line())
                .child(link(s, Advanced, "高级配置", "规则集、代理组与配置文件")),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(title("分流规则"))
                .child(action("添加规则", false, move || s.open(NewRule))),
        )
        .child(dynamic(move || {
            let p = Profile::parse(&s.profile.get()).ok();
            let list = p
                .as_ref()
                .and_then(|p| p.0["rules"].as_sequence())
                .cloned()
                .unwrap_or_default();
            let more = list.len() > 24;
            card()
                .children(list.into_iter().take(24).enumerate().map(|(index, r)| {
                    let raw = r.as_str().unwrap_or("");
                    let values: Vec<_> = raw.split(',').filter(|x| *x != "no-resolve").collect();
                    let name = match values.first().copied() {
                        Some("MATCH") => "其他流量",
                        _ => values.get(1).copied().unwrap_or(raw),
                    };
                    let target = match values.last().copied() {
                        Some("DIRECT") => "直连",
                        Some("REJECT") => "拦截",
                        Some(name) => name,
                        _ => "—",
                    };
                    view()
                        .child(row(
                            "route",
                            name,
                            format!(
                                "{}   ·   {}",
                                values.first().copied().unwrap_or("规则"),
                                target
                            ),
                            icon("next", MUTED, 16.),
                            move || s.open(Confirm("rule", index.to_string())),
                        ))
                        .child(line())
                }))
                .child(more.then(|| link(s, Editor("rules"), "查看全部规则", "按顺序编辑")))
        }))
        .into_element()
}
fn dns(s: State) -> AnyElement {
    let custom = signal(false);
    let resolver = signal(String::new());
    view()
        .gap_4()
        .child(title("上游解析器"))
        .child(dynamic(move || {
            let profile = Profile::parse(&s.profile.get()).ok();
            let current = profile
                .as_ref()
                .and_then(|p| p.0["dns"]["nameserver"][0].as_str())
                .unwrap_or("");
            card()
                .children(
                    [
                        ("Cloudflare", "1.1.1.1"),
                        ("Quad9", "9.9.9.9"),
                        ("阿里公共 DNS", "223.5.5.5"),
                        ("DNSPod", "119.29.29.29"),
                    ]
                    .into_iter()
                    .map(|(name, ip)| {
                        view()
                            .child(row(
                                "dns",
                                name,
                                ip,
                                if ip == current {
                                    icon("ok", TEAL, 19.)
                                } else {
                                    view().into_element()
                                },
                                move || s.edit(false, |p| p.resolver(ip)),
                            ))
                            .child(line())
                    }),
                )
                .child(row(
                    "plus",
                    "自定义解析器",
                    if current.is_empty() {
                        "IP、DoH 或 DoT"
                    } else {
                        current
                    },
                    icon("next", MUTED, 16.),
                    move || custom.set(true),
                ))
        }))
        .child(dynamic(move || {
            custom.get().then(|| {
                card()
                    .p_4()
                    .gap_3()
                    .child(form(
                        resolver,
                        "解析器地址",
                        "https://dns.example/dns-query",
                        false,
                    ))
                    .child(action("应用解析器", true, move || {
                        s.edit(true, |p| p.resolver(&resolver.get_untracked()))
                    }))
            })
        }))
        .child(
            card()
                .child(link(s, Editor("dns"), "DNS 配置", "解析策略与 Fake IP"))
                .child(
                    (!PHONE)
                        .then(|| action("清除 DNS 缓存", false, move || s.call("flush", ""))),
                ),
        )
        .into_element()
}
fn new_rule(s: State) -> AnyElement {
    let pattern = signal(String::new());
    let route = signal("DIRECT");
    card()
        .p_5()
        .gap_4()
        .child(form(pattern, "域名、IP 或网段", "example.com", false))
        .child(note("匹配后使用"))
        .child(dynamic(move || {
            segment(vec![
                (
                    "直连",
                    route.get() == "DIRECT",
                    Box::new(move || route.set("DIRECT")),
                ),
                (
                    "代理",
                    route.get() == "proxy",
                    Box::new(move || route.set("proxy")),
                ),
                (
                    "拦截",
                    route.get() == "REJECT",
                    Box::new(move || route.set("REJECT")),
                ),
            ])
        }))
        .child(note("新规则优先匹配。同一地址已有的快捷规则会被替换。"))
        .child(action("保存规则", true, move || {
            s.edit(true, |p| {
                p.exception(&pattern.get_untracked(), route.get_untracked())
            })
        }))
        .into_element()
}
fn editor(s: State, key: &'static str) -> AnyElement {
    let raw = s.profile.get_untracked();
    let body = if key == "yaml" {
        raw
    } else {
        Profile::parse(&raw)
            .and_then(|p| p.section(key))
            .unwrap_or_default()
    };
    let edit = signal(body);
    view()
        .gap_4()
        .child(note(format!(
            "{}   ·   配置可能包含密码，请勿分享截图。",
            key
        )))
        .child(
            input()
                .multiline(true)
                .value(move || edit.get())
                .on_change(move |v: &str| edit.set(v.into()))
                .h(px(350.))
                .p_4()
                .text_size(px(14.))
                .bg(rgb(WHITE))
                .rounded(px(12.))
                .text_color(rgb(INK)),
        )
        .child(action("保存并应用", true, move || {
            if key == "yaml" {
                s.submit("apply", &edit.get_untracked())
            } else {
                s.edit(true, |p| p.change(key, &edit.get_untracked()))
            }
        }))
        .into_element()
}

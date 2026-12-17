//! The same signal graph drives desktop windows and both VPN hosts.
use nsh_base::{button, input};
use nsh_core::{element::desktop::window as app_window, prelude::*};
use pixiu_core::Profile;
use serde_json::{Value, json};
use std::time::Duration;
#[cfg(target_os = "ios")]
mod ios;
mod port;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod tray;
#[cfg(target_os = "android")]
nsh::main!(mobile_root());

// Embedded hosts bypass the nsh packager. Apply the very same declaration
// here, otherwise the engine denies even a handler the host has registered.
#[cfg(any(target_os = "android", target_os = "ios", test))]
fn mobile_root() -> nsh_core::element::Root {
    let manifest: Value = serde_json::from_str(include_str!("../nsh.json")).expect("nsh.json");
    let access = nsh_core::access::Capabilities::from_json(&manifest["capabilities"])
        .expect("invalid NSH capabilities");
    nsh_core::element::Root::of::<App>().capabilities(access)
}

#[test]
fn mobile_host_has_only_the_pixiu_handler() {
    assert_eq!(mobile_root().capabilities_ref().unwrap().host, ["pixiu"]);
}

#[native_module("pixiu/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

const INK: u32 = 0x122c43;
const DIM: u32 = 0x4d6175;
const LINE: u32 = 0xd4dfe9;
const BLUE: u32 = 0x185ab8;
const MINT: u32 = 0x96ead9;
const PAPER: u32 = 0xf4f7fa;
const PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));
const PAGES: [&str; 8] = [
    "总览", "设备", "路由", "节点", "分流", "连接", "日志", "工具",
];
fn wide() -> bool {
    window().width >= px(760.)
}

#[derive(Clone, Copy)]
struct State {
    tab: Signal<usize>,
    busy: Signal<bool>,
    error: Signal<bool>,
    message: Signal<String>,
    status: Signal<Value>,
    output: Signal<String>,
    profile: Signal<String>,
    editor: Signal<String>,
    section: Signal<String>,
    query: Signal<String>,
    selected: Signal<String>,
    url: Signal<String>,
    wifi: Signal<String>,
}
impl State {
    fn new() -> Self {
        Self {
            tab: signal(0),
            busy: signal(false),
            error: signal(false),
            message: signal(String::new()),
            status: signal(Value::Null),
            output: signal(String::new()),
            profile: signal(String::new()),
            editor: signal(String::new()),
            section: signal("dns".into()),
            query: signal(String::new()),
            selected: signal(String::new()),
            url: signal(String::new()),
            wifi: signal(String::new()),
        }
    }
    fn fail(self, err: impl ToString) {
        self.error.set(true);
        self.message.set(err.to_string());
    }
    fn edit(self, key: &str) {
        let raw = self.profile.get_untracked();
        let value = if key == "yaml" {
            Ok(raw)
        } else {
            Profile::parse(&raw).and_then(|p| p.section(key))
        };
        match value {
            Ok(text) => {
                self.section.set(key.into());
                self.editor.set(text);
            }
            Err(e) => self.fail(e),
        }
    }
    fn apply(self, change: impl FnOnce(&mut Profile) -> anyhow::Result<()>) {
        let mut result = Profile::parse(&self.profile.get_untracked());
        let yaml = result
            .as_mut()
            .map_err(|e| e.to_string())
            .and_then(|p| change(p).and_then(|_| p.yaml()).map_err(|e| e.to_string()));
        match yaml {
            Ok(body) => self.call("apply", &body),
            Err(e) => self.fail(e),
        }
    }
    fn call(self, op: &'static str, arg: &str) {
        if self.busy.get_untracked() {
            return;
        }
        let arg = arg.to_owned();
        self.busy.set(true);
        self.error.set(false);
        self.message.set("正在处理…".into());
        spawn(async move {
            let result = port::execute(op, &arg).await;
            self.busy.set(false);
            match result {
                Err(e) => self.fail(e),
                Ok(v) => {
                    if let Some(status) = v.get("status") {
                        self.status.set(status.clone());
                    }
                    if let Some(yaml) = v["profile"].as_str() {
                        self.profile.set(yaml.to_owned());
                        self.edit(&self.section.get_untracked());
                    }
                    if let Some(list) = v["wifi"].as_str() {
                        self.wifi.set(list.into());
                    }
                    if let Some(url) = v["url"].as_str() {
                        self.url.set(url.into());
                    }
                    if let Some(name) = v["selected"].as_str() {
                        self.selected.set(name.to_owned());
                    }
                    if let Some(out) = v["output"].as_str() {
                        self.output.set(out.to_owned());
                    }
                    self.message
                        .set(v["message"].as_str().unwrap_or("已刷新").to_owned());
                }
            }
        });
    }
    fn go(self, i: usize) {
        if self.busy.get_untracked() {
            return;
        }
        self.tab.set(i);
        self.output.set(String::new());
        self.query.set(String::new());
        self.message.set(String::new());
        self.error.set(false);
        match i {
            0 | 1 => self.call("status", ""),
            2 => self.call("routes", ""),
            3 if self.profile.get_untracked().is_empty() => self.call("load", ""),
            5 => self.call("connections", ""),
            6 => self.call("logs", ""),
            _ => {}
        }
    }
}

#[component]
pub fn App() -> impl IntoElement {
    app_window().id("main").title("Pixiu").content(shell)
}

fn shell() -> impl IntoElement {
    let state = State::new();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    tray::install(state);
    spawn(async move {
        state.call("load", "");
        loop {
            timer(Duration::from_secs(8)).await;
            if state.busy.get_untracked() || !matches!(state.tab.get_untracked(), 0 | 1 | 5 | 6) {
                continue;
            }
            let tab = state.tab.get_untracked();
            let op = match tab {
                5 => "connections",
                6 => "logs",
                _ => "status",
            };
            let result = port::execute(op, "").await;
            if state.busy.get_untracked() || state.tab.get_untracked() != tab {
                continue;
            }
            if let Ok(v) = result {
                if let Some(name) = v["selected"].as_str() {
                    state.selected.set(name.into());
                }
                if let Some(status) = v.get("status") {
                    state.status.set(status.clone());
                }
                if let Some(out) = v["output"].as_str() {
                    state.output.set(out.into());
                }
            }
        }
    });
    view()
        .flex_1()
        .bg(rgb(PAPER))
        .style_when(wide, |v| v.flex_row())
        .child(
            view()
                .bg(rgb(INK))
                .pt_safe_area_plus(px(14.))
                .px_3()
                .pb_3()
                .style_when(wide, |v| v.w(px(196.)).pt_6())
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .pb_3()
                        .child(view().w(px(8.)).h(px(22.)).rounded(px(4.)).bg(rgb(MINT)))
                        .child(
                            text("Pixiu")
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(23.))
                                .text_color(rgb(0xffffff)),
                        )
                        .child(text("貔貅").text_size(px(14.)).text_color(rgb(MINT))),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(3.))
                        .style_when(wide, |v| v.flex_col().gap_2())
                        .children(PAGES.iter().enumerate().map(move |(i, &label)| {
                            let active = move || state.tab.get() == i;
                            button()
                                .px_3()
                                .py(px(10.))
                                .rounded(px(7.))
                                .items_center()
                                .style_when(|| !wide(), |v| v.w(relative(0.234)).flex_grow(1.0))
                                .style_when(wide, |v| v.items_start().py_3().w(relative(1.)))
                                .style_when(active, |v| v.bg(rgb(0x244865)))
                                .active(|s| s.opacity(0.6))
                                .on_press(move || state.go(i))
                                .child(
                                    text(label)
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || {
                                            if active() { rgb(MINT) } else { rgb(0xecf4fb) }
                                        }),
                                )
                        })),
                ),
        )
        .child(
            view()
                .flex_1()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_3()
                        .bg(rgb(0xffffff))
                        .border_b_1()
                        .border_b_color(rgb(LINE))
                        .child(
                            text(move || PAGES[state.tab.get()])
                                .text_size(px(19.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK)),
                        )
                        .child(
                            text(move || state.message.get())
                                .flex_1()
                                .text_size(px(13.))
                                .text_color(move || {
                                    if state.error.get() {
                                        rgb(0xab302b)
                                    } else {
                                        rgb(DIM)
                                    }
                                }),
                        )
                        .child(action("刷新", false, move || {
                            state.go(state.tab.get_untracked())
                        })),
                )
                .child(dynamic(move || {
                    let i = state.tab.get();
                    scroll().flex_1().child(
                        view()
                            .p_4()
                            .gap_4()
                            .pb_safe_area_plus(px(22.))
                            .style_when(wide, |v| v.p_6())
                            .child(match i {
                                0 => overview(state),
                                1 => peers(state),
                                2 => routes(state),
                                3 => nodes(state),
                                4 => policy(state),
                                5 => connections(state),
                                6 => logs(state),
                                _ => tools(state),
                            }),
                    )
                })),
        )
}

fn action(label: &'static str, primary: bool, f: impl Fn() + 'static) -> AnyElement {
    button()
        .on_press(f)
        .rounded(px(7.))
        .px_3()
        .py(px(11.))
        .bg(rgb(if primary { BLUE } else { 0xe3ecf6 }))
        .active(|s| s.opacity(0.65))
        .focus_visible(|s| s.border_2().border_color(rgb(0x009c90)))
        .child(
            text(label)
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if primary { 0xffffff } else { 0x184875 })),
        )
        .into_element()
}
fn field(value: Signal<String>, label: &'static str, masked: bool) -> AnyElement {
    input()
        .placeholder(label)
        .value(move || value.get())
        .on_change(move |v: &str| value.set(v.into()))
        .masked(masked)
        .text_size(px(15.))
        .text_color(rgb(INK))
        .bg(rgb(0xffffff))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(7.))
        .p_3()
        .into_element()
}
fn title(label: &'static str) -> AnyElement {
    text(label)
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(INK))
        .into_element()
}
fn note(label: &'static str) -> AnyElement {
    text(label)
        .text_color(rgb(DIM))
        .text_size(px(14.))
        .into_element()
}
fn actions(children: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .children(children)
        .into_element()
}
fn output(s: State) -> AnyElement {
    view()
        .gap_3()
        .child(field(s.query, "筛选结果", false))
        .child(
            text(move || {
                let q = s.query.get().to_lowercase();
                s.output.with(|out| {
                    out.lines()
                        .filter(|l| l.to_lowercase().contains(&q))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
            })
            .text_color(rgb(INK))
            .selectable(true)
            .text_size(px(14.)),
        )
        .into_element()
}
fn display(v: &Value) -> String {
    v.as_str()
        .filter(|x| !x.is_empty())
        .unwrap_or("—")
        .to_owned()
}
fn overview(s: State) -> AnyElement {
    let address = move || {
        s.status.with(|v| {
            v["netbirdIp"]
                .as_str()
                .filter(|ip| !ip.is_empty())
                .unwrap_or("尚未连接")
                .to_owned()
        })
    };
    view()
        .gap_4()
        .child(
            view()
                .bg(rgb(INK))
                .rounded(px(14.))
                .p_5()
                .gap_3()
                .child(
                    text(move || {
                        s.status
                            .with(|v| format!("NetBird   ·   {}", display(&v["daemonStatus"])))
                    })
                    .text_color(rgb(MINT))
                    .text_size(px(15.)),
                )
                .child(
                    text(address)
                        .text_size(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .selectable(true),
                )
                .child(
                    text(move || {
                        s.status.with(|v| {
                            format!(
                                "{}{} 台设备",
                                v["fqdn"]
                                    .as_str()
                                    .filter(|s| !s.is_empty())
                                    .map(|name| format!("{name}   /   "))
                                    .unwrap_or_default(),
                                v["peers"]["details"].as_array().map_or(0, Vec::len)
                            )
                        })
                    })
                    .text_color(rgb(0xd0dfea)),
                )
                .child(actions(vec![
                    action("连接内网", true, move || s.call("up", "")),
                    action("断开", false, move || s.call("down", "")),
                    action("设备详情", false, move || s.go(1)),
                ])),
        )
        .child(title("流量路径"))
        .child(
            view()
                .p_4()
                .rounded(px(10.))
                .bg(rgb(0xffffff))
                .gap_3()
                .child(
                    text("内网    ───    NetBird")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK)),
                )
                .child(note("覆盖网段与已选择的非默认网络"))
                .child(view().h(px(1.)).bg(rgb(LINE)))
                .child(
                    text(move || {
                        format!(
                            "公网    ───    Mihomo    /    {}",
                            s.status.with(|v| match v["engine"].as_str() {
                                Some("stopped") => "已停止".into(),
                                Some(info) if info.starts_with("running ") => "运行中".into(),
                                _ => display(&v["engine"]),
                            })
                        )
                    })
                    .text_color(rgb(INK))
                    .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text(move || {
                        format!(
                            "当前出口    {}",
                            s.selected.with(|v| if v.is_empty() {
                                "未指定".to_owned()
                            } else {
                                v.clone()
                            })
                        )
                    })
                    .text_color(rgb(DIM)),
                )
                .child(actions(if PHONE {
                    vec![
                        action("选择节点", true, move || s.go(3)),
                        action("停用出口", false, move || s.call("clear", "")),
                    ]
                } else {
                    vec![
                        action("启动", true, move || s.call("start", "")),
                        action("停止", false, move || s.call("stop", "")),
                        action("选择节点", false, move || s.go(3)),
                    ]
                })),
        )
        .child(
            text(move || {
                s.status
                    .with(|v| v["notice"].as_str().unwrap_or("").to_owned())
            })
            .text_color(rgb(DIM)),
        )
        .child(actions(vec![
            action("完整 NetBird 客户端", false, move || {
                s.call("native", "")
            }),
            action("网络诊断", false, move || s.go(7)),
        ]))
        .child(
            text(move || s.output.get())
                .text_color(rgb(INK))
                .selectable(true),
        )
        .into_element()
}
fn peers(s: State) -> AnyElement {
    view()
        .gap_3()
        .child(field(s.query, "按设备名或 IP 筛选", false))
        .child(dynamic(move || {
            let q = s.query.get().to_lowercase();
            let v = s.status.get();
            let items = v["peers"]["details"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p.to_string().to_lowercase().contains(&q))
                .map(|p| {
                    let details = p.clone();
                    button()
                        .items_start()
                        .p_3()
                        .gap_1()
                        .rounded(px(8.))
                        .bg(rgb(0xffffff))
                        .active(|v| v.opacity(0.65))
                        .on_press(move || {
                            s.output
                                .set(serde_json::to_string_pretty(&details).unwrap_or_default())
                        })
                        .child(
                            text(display(&p["fqdn"]))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(INK)),
                        )
                        .child(
                            text(format!(
                                "{}    {}    {}",
                                display(&p["netbirdIp"]),
                                display(&p["status"]),
                                display(&p["connectionType"])
                            ))
                            .text_color(rgb(DIM)),
                        )
                })
                .collect::<Vec<_>>();
            view()
                .gap_2()
                .child(
                    items
                        .is_empty()
                        .then(|| note("没有匹配的设备，请确认 NetBird 已连接。")),
                )
                .children(items)
        }))
        .child(
            text(move || s.output.get())
                .selectable(true)
                .text_color(rgb(INK)),
        )
        .into_element()
}
fn routes(s: State) -> AnyElement {
    let name = signal(String::new());
    view()
        .gap_3()
        .child(title("NetBird 网络"))
        .child(field(name, "网络名称", false))
        .child(actions(vec![
            action("选择网络", true, move || {
                s.call("select-route", &name.get_untracked())
            }),
            action("取消选择", false, move || {
                s.call("deselect-route", &name.get_untracked())
            }),
        ]))
        .child(output(s))
        .into_element()
}
fn nodes(s: State) -> AnyElement {
    let url = s.url;
    let name = signal(String::new());
    let addr = signal(String::new());
    let user = signal(String::new());
    let secret = signal(String::new());
    let kind = signal("ss".to_owned());
    let preset = signal(String::new());
    view()
        .gap_3()
        .child(title("订阅与出口"))
        .child(field(url, "订阅 URL", true))
        .child((!PHONE).then(|| {
            actions(vec![action("从 NetBird 发现订阅", false, move || {
                s.call("discover", "")
            })])
        }))
        .child(actions(vec![
            action("导入订阅", true, move || {
                s.call("subscribe", &url.get_untracked())
            }),
            action("编辑配置", false, move || {
                s.edit("yaml");
                s.go(4);
            }),
        ]))
        .child(dynamic(move || {
            let entries = Profile::parse(&s.profile.get())
                .map(|v| v.nodes())
                .unwrap_or_else(|_| json!([]));
            let rows = entries
                .as_array()
                .into_iter()
                .flatten()
                .map(|n| {
                    let name = display(&n["name"]);
                    let selected = name.clone();
                    button()
                        .p_3()
                        .gap_1()
                        .items_start()
                        .bg(rgb(0xffffff))
                        .rounded(px(8.))
                        .on_press(move || s.call("select", &name))
                        .child(
                            text(move || {
                                if selected == s.selected.get() {
                                    format!("✓  {selected}")
                                } else {
                                    selected.clone()
                                }
                            })
                            .text_color(rgb(BLUE))
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            text(format!(
                                "{}    {}:{}",
                                display(&n["type"]),
                                display(&n["server"]),
                                n["port"]
                            ))
                            .text_color(rgb(DIM)),
                        )
                })
                .collect::<Vec<_>>();
            view()
                .gap_2()
                .child(
                    rows.is_empty()
                        .then(|| note("从订阅导入，或添加第一个节点。")),
                )
                .children(rows)
        }))
        .child(title("新增节点"))
        .child(actions(
            ["ss", "socks5", "http"]
                .into_iter()
                .map(|k| {
                    button()
                        .p_3()
                        .rounded(px(7.))
                        .bg(move || rgb(if kind.get() == k { BLUE } else { 0xe3ecf6 }))
                        .on_press(move || kind.set(k.to_owned()))
                        .child(
                            text(k).text_color(move || {
                                rgb(if kind.get() == k { 0xffffff } else { INK })
                            }),
                        )
                        .into_element()
                })
                .collect(),
        ))
        .child(field(name, "节点名称", false))
        .child(field(addr, "主机:端口", false))
        .child(field(user, "SS 加密方式 / 用户名", false))
        .child(field(secret, "密码", true))
        .child(actions(vec![action("添加并应用", true, move || {
            s.apply(|p| {
                p.add(
                    &kind.get_untracked(),
                    &name.get_untracked(),
                    &addr.get_untracked(),
                    &user.get_untracked(),
                    &secret.get_untracked(),
                )
            });
            secret.set(String::new());
        })]))
        .child((!PHONE).then(|| {
            view()
                .gap_3()
                .child(title("本地配置"))
                .child(note("按名称另存当前配置。切换前请先另存要保留的修改。"))
                .child(field(preset, "配置名称", false))
                .child(actions(vec![
                    action("另存", false, move || {
                        s.call("save-profile", &preset.get_untracked())
                    }),
                    action("列出", false, move || s.call("list-profiles", "")),
                    action("切换", true, move || {
                        s.call("restore", &preset.get_untracked())
                    }),
                ]))
                .child(
                    text(move || s.output.get())
                        .text_color(rgb(INK))
                        .selectable(true),
                )
        }))
        .into_element()
}
fn policy(s: State) -> AnyElement {
    let resolver = signal(String::new());
    let domain = signal(String::new());
    view()
        .gap_3()
        .child(title("Mihomo 配置"))
        .child(PHONE.then(|| note("隧道由系统 VPN 管理。DNS 入口与内网后缀由 NetBird 自动配置。")))
        .child(title("上游 DNS"))
        .child(field(
            resolver,
            "如 1.1.1.1 或 https://dns.example/dns-query",
            false,
        ))
        .child(actions(vec![action(
            "替换默认解析器",
            false,
            move || s.apply(|p| p.resolver(&resolver.get_untracked())),
        )]))
        .child(title("优先分流规则"))
        .child(field(domain, "域名后缀、IP 地址或 CIDR", false))
        .child(actions(
            [
                ("走代理", "proxy"),
                ("直接连接", "DIRECT"),
                ("拦截", "REJECT"),
            ]
            .into_iter()
            .map(|(label, target)| {
                action(label, false, move || {
                    s.apply(|p| p.exception(&domain.get_untracked(), target))
                })
            })
            .collect(),
        ))
        .child(title("高级编辑"))
        .child(actions(vec![
            action("DNS", false, move || s.edit("dns")),
            action("规则", false, move || s.edit("rules")),
            action("规则集", false, move || s.edit("rule-providers")),
            action("代理组", false, move || s.edit("proxy-groups")),
            action("代理集", false, move || s.edit("proxy-providers")),
            action("域名映射", false, move || s.edit("hosts")),
            action("嗅探", false, move || s.edit("sniffer")),
            action("TUN", false, move || {
                if PHONE {
                    s.call("native", "")
                } else {
                    s.edit("tun")
                }
            }),
            action("完整 YAML", false, move || s.edit("yaml")),
        ]))
        .child(
            text(move || format!("正在编辑  {}   ·   YAML", s.section.get())).text_color(rgb(DIM)),
        )
        .child(
            input()
                .multiline(true)
                .value(move || s.editor.get())
                .on_change(move |v: &str| s.editor.set(v.into()))
                .h(px(260.))
                .p_3()
                .text_size(px(14.))
                .bg(rgb(0xffffff))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(8.))
                .text_color(rgb(INK)),
        )
        .child(actions(vec![
            action("保存并应用", true, move || {
                let key = s.section.get_untracked();
                let raw = s.editor.get_untracked();
                if key == "yaml" {
                    s.call("apply", &raw)
                } else {
                    s.apply(|p| p.change(&key, &raw))
                }
            }),
            action("还原编辑", false, move || {
                s.edit(&s.section.get_untracked())
            }),
        ]))
        .child(title("切换模式"))
        .child(actions(
            [("规则模式", "rule"), ("全局", "global"), ("直连", "direct")]
                .into_iter()
                .map(|(label, m)| action(label, false, move || s.apply(|p| p.change("mode", m))))
                .collect(),
        ))
        .child(note(
            "完整配置可能含有密码。更换编辑区或切换模式会丢弃未保存的修改。",
        ))
        .into_element()
}
fn connections(s: State) -> AnyElement {
    let id = signal(String::new());
    view()
        .gap_3()
        .child(title("活动连接"))
        .child(field(id, "连接 ID", false))
        .child(actions(vec![action("关闭连接", false, move || {
            s.call("close", &id.get_untracked())
        })]))
        .child(output(s))
        .into_element()
}
fn logs(s: State) -> AnyElement {
    view()
        .gap_3()
        .child(title("运行日志"))
        .child(actions(
            ["debug", "info", "warning", "error"]
                .into_iter()
                .map(|level| {
                    action(level, false, move || {
                        s.apply(|p| p.change("log-level", level))
                    })
                })
                .collect(),
        ))
        .child(output(s))
        .into_element()
}
fn tools(s: State) -> AnyElement {
    let name = signal(String::new());
    view()
        .gap_3()
        .child(title("Wi-Fi 黑名单"))
        .child(note(
            "每行一个网络名。连接这些网络时，Pixiu 会阻止自动启动。",
        ))
        .child(
            input()
                .value(move || s.wifi.get())
                .multiline(true)
                .h(px(90.))
                .p_3()
                .bg(rgb(0xffffff))
                .text_color(rgb(INK))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(7.))
                .on_change(move |v: &str| s.wifi.set(v.to_owned())),
        )
        .child(actions(vec![action("保存黑名单", false, move || {
            s.call("wifi", &s.wifi.get_untracked())
        })]))
        .child(title("NetBird 管理"))
        .child(actions(vec![
            action("完整 NetBird 客户端", true, move || {
                s.call("native", "")
            }),
            action("诊断信息", false, move || s.call("details", "")),
        ]))
        .child((!PHONE).then(|| {
            view()
                .gap_3()
                .child(field(name, "配置名称 / 管理服务器 URL", false))
                .child(actions(vec![
                    action("登录", false, move || {
                        s.call("login", &name.get_untracked())
                    }),
                    action("延长会话", false, move || s.call("extend", "")),
                    action("列出配置", false, move || s.call("profiles", "")),
                    action("添加配置", false, move || {
                        s.call("add-profile", &name.get_untracked())
                    }),
                    action("切换配置", false, move || {
                        s.call("switch-profile", &name.get_untracked())
                    }),
                ]))
                .child(title("Mihomo 工具"))
                .child(actions(vec![
                    action("版本", false, move || s.call("version", "")),
                    action("代理组", false, move || s.call("groups", "")),
                    action("规则列表", false, move || s.call("rules", "")),
                    action("规则集状态", false, move || {
                        s.call("rule-providers", "")
                    }),
                    action("代理集状态", false, move || {
                        s.call("proxy-providers", "")
                    }),
                    action("内存用量", false, move || s.call("memory", "")),
                    action("清除 DNS 缓存", false, move || s.call("flush", "")),
                    action("打开配置目录", false, move || s.call("folder", "")),
                ]))
        }))
        .child(output(s))
        .into_element()
}

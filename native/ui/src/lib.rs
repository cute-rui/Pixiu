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
    let root = mobile_root();
    let access = root.capabilities_ref().unwrap();
    assert_eq!(access.host, ["pixiu"]);
    assert!(access.clipboard);
    assert!(access.open_url.is_some());
}

#[native_module("pixiu/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

mod apps;
mod art;
mod controls;
mod dashboard;
mod local_rules;
mod resources;
mod settings;
mod ssh;
mod state;
mod traffic;
use Page::*;
use art::*;
use controls::*;
use state::{Page, State};

const INK: u32 = 0x132f34;
const MUTED: u32 = 0x566e74;
const SOFT: u32 = 0xe5f4ee;
const PAPER: u32 = 0xf2f6f5;
const WHITE: u32 = 0xffffff;
const TEAL: u32 = 0x086b59;
const MINT: u32 = 0x9df2c7;
const LINE: u32 = 0xdde7e4;
const RED: u32 = 0xb43a37;
const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));
const ANDROID: bool = cfg!(target_os = "android");
// NSH disposes the effect's tasks and timers when visibility changes.
// Inactive windows remain visible and should still receive updates.
fn while_visible(f: impl Fn() + 'static) {
    let visible = computed(|| lifecycle() != nsh_core::platform::Lifecycle::Background);
    effect(move || {
        if visible.get() {
            f();
        }
    });
}
fn compact() -> bool {
    !wide() && window().height < px(715.)
}
fn wide() -> bool {
    window().width >= px(780.)
}

#[component]
pub fn App() -> impl IntoElement {
    app_window().id("main").title("Pixiu").content(shell)
}

fn shell() -> impl IntoElement {
    let s = State::new();
    provide_context(s);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    tray::install(s);
    on_back_press(move || s.back());
    s.start();
    view()
        .flex_1()
        .bg(rgb(PAPER))
        .style_when(wide, |v| v.flex_row())
        .child(dynamic(move || wide().then(|| navigation(s, true))))
        .child(
            view()
                .flex_1()
                .child(header(s))
                .child(dynamic(move || {
                    let msg = s.message.get();
                    let failed = s.error.get();
                    (!msg.is_empty()).then(|| {
                        button()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .px_4()
                            .py_2()
                            .bg(rgb(if failed { 0xffebe7 } else { SOFT }))
                            .on_press(move || s.message.set(String::new()))
                            .child(
                                text(msg)
                                    .text_size(px(13.))
                                    .text_color(rgb(if failed { RED } else { TEAL }))
                                    .flex_1()
                                    .number_of_lines(3),
                            )
                            .child(icon("x", MUTED, 16.))
                    })
                }))
                .child(dynamic(move || {
                    let page = s.page.get();
                    if let Ssh(id) = page {
                        return ssh::session(s, id);
                    }
                    scroll()
                        .keyboard_taps(KeyboardTaps::Handled)
                        .flex_1()
                        .child(
                            view()
                                .p_4()
                                .gap_4()
                                .pb_6()
                                .style_when(compact, |v| v.p_3())
                                .style_when(wide, |v| v.px_8().pb_8().pt_4().gap_5())
                                .child(match page {
                                    LocalRules => local_rules::list(s),
                                    EditGroup(index) => local_rules::editor(s, index),
                                    Home => dashboard::home(s),
                                    Devices => dashboard::devices(s),
                                    Routes => dashboard::routes(s),
                                    Peer(ref id) => dashboard::peer(s, id),
                                    Nodes | AddNode(_) | Import | Policy | Dns | NewRule
                                    | Editor(_) | Saved | SaveAs => traffic::page(s, page),
                                    _ => settings::page(s, page),
                                }),
                        )
                        .into_element()
                })),
        )
        .child(dynamic(move || (!wide()).then(|| navigation(s, false))))
}

fn navigation(s: State, side: bool) -> AnyElement {
    let items = if side {
        vec![Home, Devices, Nodes, Policy, Activity, Logs, Settings]
    } else {
        vec![Home, Devices, Nodes, Policy, Settings]
    };
    view()
        .bg(rgb(WHITE))
        .style_when(wide, |v| {
            v.w(px(194.))
                .border_r_1()
                .border_r_color(rgb(LINE))
                .px_3()
                .py_6()
                .gap_1()
        })
        .style_when(
            || !wide(),
            |v| {
                v.flex_row()
                    .border_t_1()
                    .border_t_color(rgb(LINE))
                    .px_1()
                    .pt_1()
                    .pb_safe_area_plus(px(5.))
            },
        )
        .child(side.then(|| {
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .px_3()
                .pb_6()
                .child(brand())
                .child(
                    text("Pixiu")
                        .text_color(rgb(INK))
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(24.)),
                )
        }))
        .children(items.into_iter().map(move |p| {
            let (title, key) = p.info();
            dynamic(move || {
                let current = s.page.get().section(side) == p;
                let color = if current { TEAL } else { MUTED };
                let target = p.clone();
                button()
                    .accessibility_label(title)
                    .style_when(wide, |v| {
                        v.flex_row()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_3()
                            .w(relative(1.))
                    })
                    .style_when(|| !wide(), |v| v.flex_1().items_center().gap(px(3.)).py_2())
                    .rounded(px(11.))
                    .bg(rgb(if current { SOFT } else { WHITE }))
                    .hover(|v| v.bg(rgb(PAPER)))
                    .active(|v| v.opacity(0.62))
                    .on_press(move || s.root(target.clone()))
                    .child(icon(key, color, if side { 19. } else { 21. }))
                    .child(
                        text(title)
                            .text_color(rgb(color))
                            .font_weight(if current {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_size(px(if side { 15. } else { 12. })),
                    )
            })
        }))
        .child(side.then(|| view().flex_1()))
        .child(side.then(|| {
            view().gap_2().px_3().child(line()).child(
                text(format!("Pixiu  /  {}", pixiu_core::release::VERSION))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED)),
            )
        }))
        .into_element()
}

fn header(s: State) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .pt_safe_area_plus(px(12.))
        .pb_1()
        .style_when(wide, |v| v.px_8().pt_6())
        .child(dynamic(move || {
            if !s.stack.get().is_empty() {
                Some(glyph("back", "返回", move || {
                    s.back();
                }))
            } else if !wide() && s.page.get() == Home {
                Some(brand())
            } else {
                None
            }
        }))
        .child(
            text(move || {
                let page = s.page.get();
                if page == Home && !wide() {
                    "Pixiu"
                } else {
                    page.info().0
                }
            })
            .font_weight(FontWeight::BOLD)
            .text_size(px(23.))
            .text_color(rgb(INK))
            .flex_1()
            .number_of_lines(1),
        )
        .child(dynamic(move || {
            s.pending.get().map(|op| {
                let label = match op {
                    "up" => "正在连接",
                    "down" => "正在断开",
                    "start" | "service" => "正在启动",
                    "stop" => "正在停止",
                    "apply" | "apps-toggle" | "apps-mode" => "正在应用",
                    "save-local-rules" => "正在保存",
                    "subscribe" => "正在导入",
                    "discover" => "正在发现",
                    "select" | "select-exit" | "deselect-exit" | "switch-profile" | "apps-use" => {
                        "正在切换"
                    }
                    "debug" => "更新调试模式",
                    "copy-logs" => "正在复制",
                    "export-logs" => "正在保存日志",
                    "check-release" => "检查更新",
                    "open-release" => "打开下载",
                    "apps" => "读取应用",
                    "status" | "load" | "logs" | "connections" | "routes" | "profiles"
                    | "preferences" | "server-info" | "local-rules" => "正在加载",
                    _ => "处理中",
                };
                view()
                    .flex_row()
                    .gap_2()
                    .items_center()
                    .child(spinner(TEAL))
                    .child(text(label).text_size(px(12.)).text_color(rgb(TEAL)))
            })
        }))
        .child(dynamic(move || {
            (s.debug.get() == "active" && s.page.get() != Logs && s.pending.get().is_none())
                .then(|| glyph("log", "正在调试", move || s.open(Logs)))
        }))
        .child(dynamic(move || {
            (s.page.get() == Home)
                .then(|| glyph("activity", "流量详情", move || s.open(Activity)))
        }))
        .child(dynamic(move || match s.page.get() {
            Nodes if s.netbird_tab.get() => Some(glyph("refresh", "刷新", move || s.refresh())),
            Nodes => Some(glyph("plus", "新增节点", move || {
                s.open(AddNode(String::new()))
            })),
            Profiles => Some(glyph("plus", "新增账户", move || s.open(AddProfile))),
            Policy => Some(glyph("plus", "新建规则", move || s.open(NewRule))),
            Home | Devices | Routes | Logs | Activity | Preferences | Apps | LocalRules => {
                Some(glyph("refresh", "刷新", move || s.refresh()))
            }
            _ => None,
        }))
        .into_element()
}

fn shown(v: &Value) -> String {
    if let Some(n) = v.as_u64() {
        return n.to_string();
    }
    v.as_str().filter(|x| !x.is_empty()).unwrap_or("—").into()
}
fn bytes(v: &Value) -> String {
    let mut amount = v
        .as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or(0.);
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if amount < 1024. {
            break;
        }
        amount /= 1024.;
        unit = next;
    }
    if unit == "B" {
        format!("{amount:.0} B")
    } else {
        format!("{amount:.1} {unit}")
    }
}

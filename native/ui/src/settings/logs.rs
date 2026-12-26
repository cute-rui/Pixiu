use super::*;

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

fn debug_panel(s: State, filters: Filters) -> AnyElement {
    dynamic(move || {
        let state = s.debug.get();
        let active = state == "active";
        let stopped = state == "stopped";
        let detail = match state {
            "active" => "最多 15 分钟 · 分享前请检查隐私。",
            "stopped" => "已停止 · 清空后返回普通日志。",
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
                move || {
                    if !active {
                        filters.reset(s);
                    }
                    s.call("debug", if active { "stop" } else { "start" })
                },
            ))
            .child(stopped.then(|| {
                view().p_2().child(action("清空调试日志", false, move || {
                    filters.reset(s);
                    s.call("debug", "clear")
                }))
            }))
    })
    .into_element()
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Scope {
    All,
    App(u32, String),
    Other,
}

// Only trust the reserved header written by the packet bridge. UID-like text
// in a hostname, app name, or nested engine message is not an attribution.
fn owner(line: &str) -> Option<(u32, &str)> {
    let (stamp, rest) = line.split_once(' ')?;
    if stamp.len() != 13 || !stamp.ends_with('Z') {
        return None;
    }
    let (_, rest) = rest.split_once(' ')?;
    let (label, _) = rest.strip_prefix("[应用 UID ")?.split_once("] [")?;
    let uid = label.split_whitespace().next()?.parse().ok()?;
    Some((uid, label))
}

fn issue(line: &str) -> bool {
    if matches!(severity(line), "warn" | "error" | "fatal") {
        return true;
    }
    let text = line.to_ascii_lowercase();
    [
        "connection reset",
        "connection close",
        "broken pipe",
        "using reject",
        " rst ",
        "timed out",
        "timeout",
        "failed to sniff",
        "connection refused",
        "no route to host",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
        || text.ends_with(" rst")
}

#[derive(Default)]
struct Group {
    name: String,
    package: String,
    total: usize,
    problems: usize,
}

fn groups(log: &str, query: &str) -> Vec<(Option<u32>, Group)> {
    let mut apps = std::collections::BTreeMap::new();
    for line in log.lines().filter(|line| !line.trim().is_empty()) {
        let app = owner(line);
        let group = apps
            .entry(app.map(|(uid, _)| uid))
            .or_insert_with(Group::default);
        group.total += 1;
        group.problems += usize::from(issue(line));
        if group.name.is_empty() {
            if let Some((uid, label)) = app {
                let (_, rest) = label.split_once(" · ").unwrap_or_default();
                let (title, package) = rest.rsplit_once(" · ").unwrap_or((rest, ""));
                group.name = if title.is_empty() {
                    format!("UID {uid}")
                } else {
                    format!("{title} · UID {uid}")
                };
                group.package = package.to_owned();
            } else {
                group.name = "系统与未识别".into();
            }
        }
    }
    let q = query.trim().to_lowercase();
    let mut items = apps
        .into_iter()
        .filter(|(_, g)| {
            q.is_empty()
                || g.name.to_lowercase().contains(&q)
                || g.package.to_lowercase().contains(&q)
        })
        .collect::<Vec<_>>();
    items.sort_by_key(|(uid, g)| {
        (
            uid.is_none(),
            std::cmp::Reverse(g.problems),
            std::cmp::Reverse(g.total),
        )
    });
    items
}

fn scoped_logs<'a>(log: &'a str, scope: &Scope, level: &str, query: &str) -> Vec<&'a str> {
    let query = query.trim().to_lowercase();
    log.lines()
        .filter(|line| {
            if line.trim().is_empty()
                || !match scope {
                    Scope::All => true,
                    Scope::Other => owner(line).is_none(),
                    Scope::App(uid, _) => owner(line).is_some_and(|(id, _)| id == *uid),
                }
            {
                return false;
            }
            let show = match level {
                "all" => true,
                "issue" => issue(line),
                "debug" => matches!(severity(line), "debug" | "trace"),
                _ => severity(line) == level,
            };
            show && (query.is_empty() || line.to_lowercase().contains(&query))
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Filters {
    scope: Signal<Scope>,
    picking: Signal<bool>,
    level: Signal<&'static str>,
    search: Signal<String>,
}

impl Filters {
    fn reset(self, s: State) {
        self.level.set("all");
        self.select(s, Scope::All);
    }

    fn select(self, s: State, scope: Scope) {
        self.scope.set(scope);
        self.picking.set(false);
        self.search.set(String::new());
        s.query.set(String::new());
    }

    fn export(self, s: State, file: bool) {
        let scope = self.scope.get_untracked();
        let level = self.level.get_untracked();
        let q = s.query.get_untracked();
        let content = s
            .output
            .with_untracked(|log| scoped_logs(log, &scope, level, &q).join("\n"));
        if content.is_empty() {
            s.fail("没有匹配的日志");
        } else if file {
            s.call("export-logs", &content);
        } else if ANDROID && content.encode_utf16().take(380001).count() > 380000 {
            s.fail("日志超出剪贴板容量，请点“保存文件”或缩小筛选范围");
        } else {
            s.call("copy-logs", &content);
        }
    }
}

fn picker(s: State, filters: Filters) -> AnyElement {
    view()
        .gap_2()
        .child(
            view()
                .flex_row()
                .gap_2()
                .items_center()
                .child(
                    view()
                        .flex_1()
                        .child(field(filters.search, "应用名、包名或 UID", false)),
                )
                .child(action("返回日志", false, move || {
                    filters.picking.set(false)
                })),
        )
        .child(dynamic(move || {
            let q = filters.search.get();
            let apps = s.output.with(|log| groups(log, &q));
            let count = apps.len();
            card()
                .child(row(
                    "log",
                    "全部应用",
                    "包括系统事件与未识别连接",
                    icon("next", MUTED, 18.),
                    move || filters.select(s, Scope::All),
                ))
                .child((count == 0).then(|| {
                    empty(
                        "computer",
                        "没有匹配的应用",
                        "请确认已通过 Mihomo 出口产生流量。",
                    )
                }))
                .children(apps.into_iter().take(100).map(move |(uid, g)| {
                    let scope = uid.map_or(Scope::Other, |uid| Scope::App(uid, g.name.clone()));
                    let detail = if g.package.is_empty() {
                        format!("{} 条记录", g.total)
                    } else {
                        format!("{} 条 · {}", g.total, g.package)
                    };
                    let end = if g.problems == 0 {
                        icon("next", MUTED, 18.)
                    } else {
                        text(format!("{} 异常", g.problems))
                            .text_size(px(12.))
                            .text_color(rgb(RED))
                            .into_element()
                    };
                    view()
                        .child(line())
                        .child(row("computer", g.name, detail, end, move || {
                            filters.select(s, scope.clone())
                        }))
                }))
                .child((count > 100).then(|| {
                    view()
                        .p_3()
                        .child(note("显示前 100 项，可按应用名或 UID 搜索。"))
                }))
        }))
        .child(note(
            "Android 10 及以上可识别来源。系统未返回应用或连接有歧义时，事件保留在“系统与未识别”。",
        ))
        .into_element()
}

fn toolbar(s: State, filters: Filters, android: bool) -> AnyElement {
    view()
        .gap_2()
        .child(dynamic(move || {
            let scope = filters.scope.get();
            let debug = s.debug.get() != "off";
            (android && debug).then(|| {
                let mut buttons = vec![
                    action("按应用", scope != Scope::All, move || {
                        filters.search.set(String::new());
                        filters.picking.set(true)
                    }),
                    action("保存文件", false, move || filters.export(s, true)),
                ];
                let selected = match scope {
                    Scope::All => None,
                    Scope::App(_, name) => Some(name),
                    Scope::Other => Some("系统与未识别".into()),
                };
                if selected.is_some() {
                    buttons.push(action("清除筛选", false, move || filters.reset(s)));
                }
                view()
                    .gap_2()
                    .child(choices(buttons))
                    .child(selected.map(note))
            })
        }))
        .child(dynamic(move || {
            let pick = filters.level.get();
            let mut items: Vec<(&'static str, bool, Box<dyn Fn()>)> = vec![];
            for (label, key) in [
                ("全部", "all"),
                ("异常", "issue"),
                ("信息", "info"),
                ("警告", "warn"),
                ("错误", "error"),
                ("调试", "debug"),
            ] {
                items.push((label, pick == key, Box::new(move || filters.level.set(key))));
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
                    filters.export(s, false)
                })),
        )
        .into_element()
}

fn events(s: State, filters: Filters) -> AnyElement {
    dynamic(move || {
        let scope = filters.scope.get();
        let level = filters.level.get();
        let q = s.query.get();
        s.output.with(|log| {
            let matches = scoped_logs(log, &scope, level, &q);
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
                        _ if issue(l) => 0x996410,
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
                        "显示最新 100 行，导出包含全部 {count} 条匹配日志"
                    )))
                }))
                .child(
                    rows.is_empty()
                        .then(|| empty("log", "暂无日志", "事件会按时间倒序显示。")),
                )
                .children(rows)
        })
    })
    .into_element()
}

pub(super) fn page(s: State) -> AnyElement {
    report(s, ANDROID)
}

fn report(s: State, android: bool) -> AnyElement {
    let filters = Filters {
        scope: signal(Scope::All),
        picking: signal(false),
        level: signal("all"),
        search: signal(String::new()),
    };
    view()
        .gap_3()
        .child(debug_panel(s, filters))
        .child(dynamic(move || {
            if android && filters.picking.get() && s.debug.get() != "off" {
                picker(s, filters)
            } else {
                view()
                    .gap_2()
                    .child(toolbar(s, filters, android))
                    .child(events(s, filters))
                    .into_element()
            }
        }))
        .child(title("记录级别"))
        .child(dynamic(move || {
            let doc = s.profile.with(|raw| Profile::parse(raw).ok());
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
#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;
    fn matched_logs<'a>(log: &'a str, level: &str, query: &str) -> Vec<&'a str> {
        scoped_logs(log, &Scope::All, level, query)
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

    #[component]
    fn LogWindow() -> impl IntoElement {
        app_window().id("main").content(|| {
            let s = State::new();
            provide_context(s);
            s.page.set(Logs);
            s.output.set("info online\nWARN first\nwarn second".into());
            view().child(page(s)).child(text(move || s.message.get()))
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

    const SAMPLE:&str = "12:00:00.100Z info [应用 UID 102 · 微信 · com.tencent.mm] [Mihomo] [TCP] weixin.qq.com:443 using DIRECT · #1
12:00:00.105Z warning [应用 UID 105 · 京东 · com.jingdong.app.mall] [Pixiu] [TCP] jd.com 隧道→应用 RST · #2
12:00:00.110Z info [应用 UID 102 · 微信 · com.tencent.mm] [Pixiu] [TCP] 应用→隧道 FIN · #1
12:00:00.115Z info [应用 UID 102 · 微信 · com.tencent.mm] [Mihomo] [TCP] using REJECT · #3
12:00:00.120Z debug [应用 UID 102 · 微信 · com.tencent.mm] [Mihomo] connection closed · #4
12:00:00.130Z warning [Android] network lost [应用 UID 102 · 微信] [Mihomo]";

    #[test]
    fn group_by_uid_with_unattributed_events_and_no_false_fin_alarm() {
        let all = groups(SAMPLE, "");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].0, Some(102));
        assert_eq!((all[0].1.total, all[0].1.problems), (4, 2));
        assert_eq!(groups(SAMPLE, "JingDong")[0].0, Some(105));
        assert_eq!(groups(SAMPLE, "UID 102").len(), 1);
        assert_eq!(
            scoped_logs(SAMPLE, &Scope::Other, "all", ""),
            vec![SAMPLE.lines().last().unwrap()]
        );
        let jd = Scope::App(105, String::new());
        assert_eq!(
            scoped_logs(SAMPLE, &jd, "issue", "rst"),
            vec![SAMPLE.lines().nth(1).unwrap()]
        );
        assert!(scoped_logs(SAMPLE, &jd, "error", "").is_empty());
    }

    #[component]
    fn AppLogWindow() -> impl IntoElement {
        app_window().id("main").content(|| {
            let s = State::new();
            provide_context(s);
            s.page.set(Logs);
            s.debug.set("stopped");
            s.output.set(SAMPLE.to_owned());
            view()
                .child(report(s, true))
                .child(text(move || s.message.get()))
        })
    }

    #[test]
    fn select_app_and_copy_only_its_suspect_events() {
        let mut app = Headless::start(EngineConfig::new(Root::of::<AppLogWindow>())).unwrap();
        app.wait_for("按应用").unwrap();
        app.press("role:button[按应用]").unwrap();
        app.wait_for("全部应用").unwrap();
        app.press("role:button[微信 · UID 102]").unwrap();
        app.wait_for("清除筛选").unwrap();
        app.press("id:log-filter >> role:button[异常]").unwrap();
        app.press("role:button[复制日志]").unwrap();
        app.wait_for("已复制日志").unwrap();
        let expected = SAMPLE
            .lines()
            .skip(3)
            .take(2)
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(app.screen().clipboard(), Some(expected.as_str()));
        app.press("role:button[清除筛选]").unwrap();
        app.wait_for("按应用").unwrap();
    }
}

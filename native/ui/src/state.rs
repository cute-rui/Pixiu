use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Devices,
    Peer(String),
    Ssh(String),
    Routes,
    Nodes,
    Import,
    AddNode(String),
    Policy,
    Dns,
    NewRule,
    LocalRules,
    EditGroup(Option<usize>),
    Editor(&'static str),
    Advanced,
    Activity,
    Logs,
    Settings,
    Profiles,
    AddProfile,
    Account(String, String),
    Server,
    Preferences,
    Demand,
    Wifi,
    Apps,
    SaveScene,
    Diagnostics,
    Saved,
    SaveAs,
    Secret,
    Providers(&'static str),
    Confirm(&'static str, String),
}
impl Page {
    pub fn info(&self) -> (&'static str, &'static str) {
        match self {
            Home => ("总览", "home"),
            Devices => ("内网", "mesh"),
            Ssh(_) => ("SSH 终端", "code"),
            Peer(_) => ("设备详情", "computer"),
            Routes => ("网络路由", "route"),
            Nodes => ("出口", "world"),
            Import => ("导入订阅", "link"),
            AddNode(n) => (
                if n.is_empty() {
                    "添加节点"
                } else {
                    "编辑节点"
                },
                "plus",
            ),
            Policy => ("分流", "route"),
            Dns => ("DNS 解析", "dns"),
            LocalRules => ("临时规则组", "route"),
            EditGroup(None) => ("新建规则组", "plus"),
            EditGroup(Some(_)) => ("编辑规则组", "route"),
            NewRule => ("添加规则", "plus"),
            Editor(_) => ("配置编辑", "code"),
            Advanced => ("高级配置", "code"),
            Activity => ("连接", "activity"),
            Logs => ("日志", "log"),
            Settings => ("设置", "settings"),
            Profiles => ("网络账户", "user"),
            AddProfile => ("添加账户", "plus"),
            Account(..) => ("账户详情", "user"),
            Server => ("管理服务器", "nodes"),
            Demand => ("按需规则", "wifi"),
            Preferences => ("连接偏好", "settings"),
            Wifi => ("Wi-Fi 限制", "wifi"),
            Apps => ("应用分流", "computer"),
            SaveScene => ("保存情景", "folder"),
            Diagnostics => ("诊断", "activity"),
            Saved => ("本地配置", "folder"),
            SaveAs => ("另存配置", "plus"),
            Secret => ("预共享密钥", "lock"),
            Providers(_) => ("运行状态", "dns"),
            Confirm(..) => ("确认操作", "info"),
        }
    }
    pub fn section(&self, side: bool) -> Page {
        match self {
            Home => Home,
            Devices | Ssh(_) | Peer(_) | Routes => Devices,
            Nodes | Import | AddNode(_) | Saved | SaveAs => Nodes,
            Policy
            | Dns
            | NewRule
            | LocalRules
            | EditGroup(_)
            | Confirm("remove-group", _)
            | Editor(_)
            | Advanced
            | Apps
            | SaveScene
            | Providers(_) => Policy,
            Activity | Logs if side => self.clone(),
            _ => Settings,
        }
    }
}

#[derive(Clone, Copy)]
pub struct State {
    // Dynamic rows and navigation buttons are disposed as soon as the active
    // page changes. Their requests must still finish and clear the busy flag.
    owner: Owner,
    pub page: Signal<Page>,
    pub stack: Signal<Vec<Page>>,
    pub pending: Signal<Option<&'static str>>,
    pub message: Signal<String>,
    pub error: Signal<bool>,
    pub status: Signal<Value>,
    connection_rev: Signal<u64>,
    pub stopping: Signal<bool>,
    pub selected: Signal<String>,
    pub delays: Signal<std::collections::HashMap<String, String>>,
    pub routes: Signal<Value>,
    pub netbird_tab: Signal<bool>,
    pub profile: Signal<String>,
    pub groups: Signal<Option<pixiu_core::local_rules::Groups>>,
    pub url: Signal<String>,
    pub wifi: Signal<String>,
    pub output: Signal<String>,
    pub debug: Signal<&'static str>,
    events: Signal<std::collections::VecDeque<String>>,
    capture_id: Signal<u64>,
    pub data: Signal<Value>,
    pub traffic: Signal<Value>,
    pub query: Signal<String>,
    pub serial: Signal<u64>,
}
impl State {
    pub fn new() -> Self {
        Self {
            owner: Owner::current(),
            page: signal(Home),
            stack: signal(vec![]),
            pending: signal(None),
            message: signal(String::new()),
            error: signal(false),
            status: signal(Value::Null),
            connection_rev: signal(0),
            stopping: signal(false),
            selected: signal(String::new()),
            delays: signal(Default::default()),
            routes: signal(json!([])),
            netbird_tab: signal(false),
            profile: signal(String::new()),
            groups: signal(None),
            url: signal(String::new()),
            wifi: signal(String::new()),
            output: signal(String::new()),
            debug: signal("off"),
            events: signal(std::collections::VecDeque::new()),
            capture_id: signal(0),
            data: signal(Value::Null),
            traffic: signal(Value::Null),
            query: signal(String::new()),
            serial: signal(0),
        }
    }
    pub fn connected(self) -> bool {
        self.status.with(|v| {
            matches!(
                v["daemonStatus"].as_str(),
                Some("Connected" | "已连接" | "connected")
            )
        })
    }
    pub fn netbird_exit(self) -> Option<String> {
        self.routes.with(|v| {
            v.as_array()?
                .iter()
                .find(|r| port::is_exit(r) && r["selected"] == true)
                .and_then(|r| r["name"].as_str())
                .map(str::to_owned)
        })
    }
    pub fn running(self) -> bool {
        if PHONE {
            return !self.selected.get().is_empty() && self.connected();
        }
        self.status.with(|v| {
            v["engine"]
                .as_str()
                .is_some_and(|x| x.starts_with("running"))
        })
    }
    pub fn root(self, page: Page) {
        self.stack.set(Vec::new());
        self.show(page);
    }
    pub fn open(self, page: Page) {
        self.stack
            .update(|stack| stack.push(self.page.get_untracked()));
        self.show(page);
    }
    pub fn back(self) -> bool {
        let mut stack = self.stack.get_untracked();
        if let Some(p) = stack.pop() {
            self.stack.set(stack);
            self.show(p);
            true
        } else if self.page.get_untracked() != Home {
            self.root(Home);
            true
        } else {
            false
        }
    }
    fn show(self, page: Page) {
        if matches!(self.page.get_untracked(), Ssh(_)) {
            self.owner.run(|| {
                spawn(async {
                    let _ = port::execute("ssh-end", "").await;
                })
            });
        }
        if self.page.get_untracked() == Activity && page != Activity {
            // Retain totals while releasing per-connection metadata.
            self.traffic.update(|v| {
                if let Some(fields) = v.as_object_mut() {
                    if let Some(Value::Array(rows)) = fields.remove("connections") {
                        fields.insert("count".into(), rows.len().into());
                    }
                }
            });
        }
        self.query.set(String::new());
        self.message.set(String::new());
        self.output.set(String::new());
        self.data.set(Value::Null);
        if page == Nodes {
            self.netbird_tab.set(self.netbird_exit().is_some());
        }
        let from_group = matches!(
            self.page.get_untracked(),
            EditGroup(_) | Confirm("remove-group", _)
        );
        let returning = page == LocalRules && from_group;
        if page != LocalRules && !matches!(page, EditGroup(_) | Confirm("remove-group", _)) {
            self.groups.set(None);
        }
        self.page.set(page);
        if !returning {
            self.refresh();
        }
    }
    pub fn refresh(self) {
        match self.page.get_untracked() {
            Home => self.call("status", ""),
            Devices | Peer(_) => self.call("status", "devices"),
            Routes => self.call("routes", ""),
            Nodes if self.profile.with_untracked(String::is_empty) => self.call("load", ""),
            Nodes => self.call("status", "nodes"),
            Activity => self.call("connections", ""),
            Logs => self.call("logs", ""),
            Profiles => self.call("profiles", ""),
            Server => self.call("server-info", ""),
            Preferences | Demand => self.call("preferences", ""),
            Saved => self.call("list-profiles", ""),
            LocalRules => self.call("local-rules", ""),
            Apps => self.call("apps", ""),
            Providers(op) => self.call(op, ""),
            _ => {}
        }
    }
    pub fn fail(self, err: impl ToString) {
        self.error.set(true);
        self.message.set(err.to_string());
    }
    pub fn edit(self, leave: bool, change: impl FnOnce(&mut Profile) -> anyhow::Result<()>) {
        let result = self
            .profile
            .with_untracked(|raw| Profile::parse(raw))
            .and_then(|mut p| {
                change(&mut p)?;
                p.yaml()
            });
        match result {
            Ok(raw) => self.request("apply", &raw, leave),
            Err(e) => self.fail(e),
        }
    }
    pub fn call(self, op: &'static str, arg: &str) {
        self.request(op, arg, false)
    }
    pub fn submit(self, op: &'static str, arg: &str) {
        self.request(op, arg, true)
    }
    fn request(self, op: &'static str, arg: &str, leave: bool) {
        // Stopping the tunnel must not queue behind a profile download, an
        // active login or a node probe. Keep those replies independently owned.
        if PHONE && op == "down" {
            if self.stopping.get_untracked() {
                return;
            }
            self.stopping.set(true);
            self.owner.run(|| {
                spawn(async move {
                    let result = port::execute("down", "").await;
                    self.stopping.set(false);
                    if let Err(e) = result {
                        self.fail(e);
                    }
                })
            });
            return;
        }
        // A slow status read can be superseded by a user action. Never run
        // two mutations at once or let an older read clear a newer spinner.
        if let Some(op) = self.pending.get_untracked() {
            if !matches!(
                op,
                "status"
                    | "logs"
                    | "connections"
                    | "routes"
                    | "profiles"
                    | "discover"
                    | "server-info"
                    | "list-profiles"
                    | "local-rules"
                    | "preferences"
            ) {
                return;
            }
        }
        if PHONE && leave {
            dismiss_keyboard();
        }
        if matches!(op, "check-release" | "discover") {
            self.data.set(Value::Null);
        }
        self.pending.set(Some(op));
        let from = self.page.get_untracked();
        let arg = arg.to_owned();
        self.error.set(false);
        self.message.set(String::new());
        self.serial.update(|x| *x += 1);
        let ticket = self.serial.get_untracked();
        let revision = self.connection_rev.get_untracked();
        self.owner.run(|| {
            spawn(async move {
                let start = std::time::Instant::now();
                let testing = (op == "test-node").then(|| arg.clone());
                let result = if op == "test-node" && PHONE {
                    // Pass one adapter to the VPN process. The saved profile may
                    // have changed since the running engine was configured.
                    let node = self.profile.with_untracked(|raw| {
                        let profile = Profile::parse(raw).ok()?;
                        let item = profile.0["proxies"]
                            .as_sequence()?
                            .iter()
                            .find(|n| n["name"].as_str() == Some(arg.as_str()))?;
                        serde_json::to_string(item).ok()
                    });
                    match node {
                        Some(node) => port::execute(op, &node).await,
                        None => Err("节点已变更，请刷新后重试".into()),
                    }
                } else if op == "open-release" {
                    if open_url(arg).await {
                        Ok(json!({}))
                    } else {
                        Err("无法打开浏览器，请从 GitHub Releases 下载".to_owned())
                    }
                } else if op == "copy-logs" {
                    match set_clipboard_text(arg).await {
                        ClipboardWrite::Failed => Err("无法写入剪贴板，请重试".to_owned()),
                        ClipboardWrite::Written | ClipboardWrite::Requested => {
                            Ok(json!({"message":"已复制日志"}))
                        }
                    }
                } else {
                    port::execute(op, &arg).await
                };
                if self.debug.get_untracked() == "active"
                    && !matches!(op, "logs" | "debug" | "copy-logs" | "export-logs")
                {
                    // Operation names are fixed. Arguments, output and error messages
                    // may carry credentials, private URLs or terminal content.
                    let (level, result) = if op == "test-node"
                        && result.as_ref().is_ok_and(|v| v["timeout"].is_string())
                    {
                        ("warning", "timeout")
                    } else if result.is_ok() {
                        ("info", "ok")
                    } else {
                        ("error", "failed")
                    };
                    let event = pixiu_core::diagnostics::event(
                        "Pixiu",
                        level,
                        &format!("{op} {result} · {}ms", start.elapsed().as_millis()),
                    );
                    self.events.update(|events| {
                        if events.len() >= 256 {
                            events.pop_front();
                        }
                        events.push_back(event)
                    });
                }
                if ticket != self.serial.get_untracked() {
                    return;
                }
                self.pending.set(None);
                if let Some(name) = testing {
                    let label = match &result {
                        Ok(v) if v["timeout"].is_string() => match v["timeout"].as_str() {
                            Some("connect") => "连接超时",
                            Some("tls") => "握手超时",
                            Some("response") => "响应超时",
                            _ => "超时",
                        }
                        .to_owned(),
                        Ok(v) if v["delay"].as_u64().is_some_and(|ms| ms > 0) => {
                            format!("{} ms", v["delay"])
                        }
                        _ => "失败".to_owned(),
                    };
                    self.delays.update(|results| {
                        results.insert(name, label);
                    });
                }
                let moved = self.page.get_untracked() != from;
                if moved {
                    self.refresh();
                }
                match result {
                    Err(e) if !moved => self.fail(e),
                    Ok(mut v) => {
                        if revision != self.connection_rev.get_untracked() {
                            strip_stale_status(&mut v);
                        }
                        let message = v.get_mut("message").map(Value::take);
                        self.sync(&mut v, !moved);
                        if moved {
                            return;
                        }
                        if leave {
                            match from {
                                Confirm("drop-node" | "restore", _) => self.root(Nodes),
                                Confirm("remove-profile" | "logout-profile", _) => {
                                    self.stack.update(|st| {
                                        st.pop();
                                    });
                                    self.back();
                                }
                                Confirm("psk", _) => {
                                    self.stack.update(|st| {
                                        st.pop();
                                    });
                                    self.back();
                                }
                                _ => {
                                    self.back();
                                }
                            }
                        } else if matches!(
                            op,
                            "apply"
                                | "select"
                                | "clear"
                                | "restore"
                                | "server"
                                | "select-exit"
                                | "deselect-exit"
                        ) {
                            self.call("status", "");
                        }
                        if let Some(Value::String(msg)) = message {
                            if !msg.is_empty() && msg != "已完成" {
                                self.message.set(msg);
                                let ticket = self.serial.get_untracked();
                                timer(Duration::from_secs(3)).await;
                                if ticket == self.serial.get_untracked()
                                    && !self.error.get_untracked()
                                {
                                    self.message.set(String::new());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            })
        });
    }
    fn connection_event(self, event: &Value) {
        if !event["status"]["daemonStatus"].is_string() {
            return;
        }
        self.connection_rev.update(|n| *n += 1);
        let mut update = event.clone();
        if port::connected(&update["status"]) {
            // A phase/address notification is intentionally small. Keep the
            // peer list already on screen until the next details refresh.
            self.status.with_untracked(|old| {
                if let Some(peers) = old.get("peers") {
                    update["status"]["peers"] = peers.clone();
                }
            });
        } else {
            update["routes"] = json!([]);
            update["traffic"] = Value::Null;
            update["selected"] = "".into();
        }
        self.sync(&mut update, true);
        if event["loginSucceeded"] == true {
            self.error.set(false);
            self.message.set("登录成功".into());
            spawn(async move {
                timer(Duration::from_secs(3)).await;
                if self.message.with_untracked(|m| m == "登录成功") {
                    self.message.set(String::new());
                }
            });
        }
    }
    fn sync(self, v: &mut Value, current: bool) {
        if PHONE && let Some(status) = v.get_mut("status") {
            self.status
                .with_untracked(|old| mark_disconnected(old, status));
        }
        for (key, signal) in [
            ("status", self.status),
            ("routes", self.routes),
            ("traffic", self.traffic),
        ] {
            if let Some(value) = v.get_mut(key) {
                if (key != "traffic" || current) && signal.with_untracked(|old| old != &*value) {
                    signal.set(value.take());
                }
            }
        }
        for (key, signal) in [
            ("profile", self.profile),
            ("wifi", self.wifi),
            ("url", self.url),
            ("selected", self.selected),
        ] {
            if let Some(Value::String(value)) = v.get_mut(key) {
                if signal.with_untracked(|old| old != &*value) {
                    if key == "profile" {
                        self.delays.update(|results| results.clear());
                    }
                    signal.set(std::mem::take(value));
                }
            }
        }
        if let Some(raw) = v["localRules"].as_str() {
            match pixiu_core::local_rules::Groups::parse(raw) {
                Ok(groups) => self.groups.set(Some(groups)),
                Err(e) => {
                    self.groups.set(None);
                    self.fail(e);
                }
            }
        }
        if let Some(state) = v["debug"].as_str() {
            let state = match state {
                "active" => "active",
                "stopped" => "stopped",
                _ => "off",
            };
            let old = self.debug.get_untracked();
            if old != state {
                if state != "stopped" {
                    self.events.update(|events| events.clear());
                }
                self.debug.set(state);
                if state == "active" {
                    let connected = self.status.with_untracked(|v| {
                        matches!(
                            v["daemonStatus"].as_str(),
                            Some("Connected" | "已连接" | "connected")
                        )
                    });
                    let selected = self.selected.get_untracked();
                    let profile = self.profile.with_untracked(|raw| Profile::parse(raw).ok());
                    let mode = match profile.as_ref().and_then(|p| p.0["mode"].as_str()) {
                        Some("global") => "global",
                        Some("direct") => "direct",
                        _ => "rule",
                    };
                    let v4 = profile.as_ref().is_some_and(|p| {
                        p.0["ipv6"].as_bool() == Some(false)
                            || p.0["proxies"].as_sequence().is_some_and(|nodes| {
                                nodes.iter().any(|node| {
                                    node["name"].as_str() == Some(selected.as_str())
                                        && node["ip-version"].as_str() == Some("ipv4")
                                })
                            })
                    });
                    let summary = format!(
                        "network connected={connected} · mode={mode} · selected={} · ipv4-only={v4}",
                        !selected.is_empty()
                    );
                    self.events.update(|events| {
                        events.push_back(pixiu_core::diagnostics::event("Pixiu", "info", &summary))
                    });
                    self.capture_id.update(|id| *id += 1);
                    let capture = self.capture_id.get_untracked();
                    self.owner.run(|| {
                        spawn(async move {
                            timer(Duration::from_secs(900)).await;
                            if self.capture_id.get_untracked() == capture
                                && self.debug.get_untracked() == "active"
                            {
                                self.debug.set("stopped");
                                if self.page.get_untracked() == Logs {
                                    self.refresh()
                                }
                            }
                        })
                    });
                }
            }
            if state != "off" && current {
                if let Some(Value::String(out)) = v.get_mut("output") {
                    *out = self.events.with_untracked(|timeline| {
                        let mut events = out.lines().collect::<Vec<_>>();
                        events.extend(timeline.iter().map(String::as_str));
                        events.sort_by(|a, b| a.get(..13).cmp(&b.get(..13)));
                        let mut merged = format!(
                            "info [Pixiu] {} · {} · UTC",
                            pixiu_core::release::VERSION,
                            std::env::consts::OS
                        );
                        merged.reserve(
                            out.len() + timeline.iter().map(|e| e.len() + 1).sum::<usize>() + 1,
                        );
                        for event in events {
                            merged.push('\n');
                            merged.push_str(event);
                        }
                        merged
                    });
                }
            }
        }
        if current {
            if let Some(Value::String(out)) = v.get_mut("output") {
                if self.output.with_untracked(|old| old != &*out) {
                    self.output.set(std::mem::take(out));
                }
            }
            if let Some(filter) = v.get_mut("appFilter").map(Value::take) {
                self.data.update(|data| {
                    data["appFilter"] = filter;
                    if let Some(apps) = v.get_mut("apps") {
                        data["apps"] = apps.take();
                    }
                });
            }
            if [
                "profiles",
                "management",
                "preferences",
                "discovery",
                "saved",
                "records",
                "release",
            ]
            .iter()
            .any(|k| v.get(*k).is_some())
            {
                self.data.set(v.take());
            }
        }
    }
    pub fn start(self) {
        if PHONE {
            on_host_event("pixiu", move |event| self.connection_event(event));
        }
        self.call("load", "");
        while_visible(move || {
            let page = self.page.get();
            let (op, scope) = match page {
                Home => ("status", ""),
                Devices | Peer(_) => ("status", "devices"),
                Nodes => ("status", "nodes"),
                Activity => ("connections", ""),
                Logs => ("logs", ""),
                _ => return,
            };
            spawn(async move {
                loop {
                    timer(Duration::from_secs(4)).await;
                    if self.pending.get_untracked().is_some()
                        || (op == "logs" && self.debug.get_untracked() == "stopped")
                    {
                        continue;
                    }
                    let ticket = self.serial.get_untracked();
                    let revision = self.connection_rev.get_untracked();
                    if let Ok(mut v) = port::execute(op, scope).await {
                        if self.page.get_untracked() == page
                            && self.serial.get_untracked() == ticket
                        {
                            if revision != self.connection_rev.get_untracked() {
                                strip_stale_status(&mut v);
                            }
                            self.sync(&mut v, true);
                        }
                    }
                }
            });
        });
    }
}

// A snapshot can be waiting for routes or traffic long after the OS
// reported a new state. Still consume unrelated data such as the profile.
fn strip_stale_status(reply: &mut Value) {
    if let Some(fields) = reply.as_object_mut() {
        for key in ["status", "selected", "routes", "traffic"] {
            fields.remove(key);
        }
    }
}

fn mark_disconnected(previous: &Value, next: &mut Value) {
    if matches!(
        next["daemonStatus"].as_str(),
        Some("未连接" | "Disconnected")
    ) && matches!(
        previous["daemonStatus"].as_str(),
        Some(
            "已断开" | "断开中" | "Disconnecting..." | "Disconnecting" | "Connected" | "已连接"
                | "重连中" | "Reconnecting..." | "Reconnecting" | "网络不可用"
        )
    ) {
        next["daemonStatus"] = "已断开".into();
    }
}

#[test]
fn a_delayed_load_cannot_reactivate_an_exit_after_disconnect() {
    let mut reply = json!({"status":{"daemonStatus":"已连接"}, "profile":"local",
                           "selected":"west", "routes":[{"selected":true}], "traffic":{"count":1}});
    strip_stale_status(&mut reply);
    assert_eq!(reply, json!({"profile":"local"}));
}

#[test]
fn retain_disconnect_confirmation_across_android_and_ios_polls() {
    for (stopping, idle) in [("断开中", "未连接"), ("Disconnecting...", "Disconnected")] {
        let mut status = json!({"daemonStatus":idle});
        mark_disconnected(&Value::Null, &mut status);
        assert_eq!(status["daemonStatus"], idle);
        for old in [stopping, "已断开"] {
            status["daemonStatus"] = idle.into();
            mark_disconnected(&json!({"daemonStatus":old}), &mut status);
            assert_eq!(status["daemonStatus"], "已断开");
        }
    }
}

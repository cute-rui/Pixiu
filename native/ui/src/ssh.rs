// The host owns authentication and the NetBird channel. Only this screen
// consumes terminal bytes. Never put them or the password in global UI state.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use nsh_base::{Terminal, TerminalApi, TerminalEvent, terminal};

fn send(op: &'static str, arg: String) {
    spawn(async move {
        let _ = port::execute(op, &arg).await;
    });
}

pub fn session(s: State, id: String) -> AnyElement {
    let screen = Owner::current();
    let host = signal(id);
    let user = signal(String::new());
    let password = signal(String::new());
    let port = signal("22".to_string());
    let ready = signal(false);
    let pending = signal(false);
    let key = signal(String::new());
    let notice = signal("使用网络身份登录，普通 SSH 服务器可填写密码。".to_string());
    let term = component_ref::<Terminal>();
    let connect = move || {
        if pending.get_untracked() {
            return;
        }
        let login = user.get_untracked();
        let Ok(number) = port.get_untracked().parse::<u16>() else {
            s.fail("端口无效");
            return;
        };
        if login.trim().is_empty() || number == 0 {
            s.fail("请填写用户名和有效端口");
            return;
        }
        let args = json!([
            host.get_untracked(),
            number,
            login,
            password.get_untracked(),
            key.get_untracked()
        ])
        .to_string();
        password.set(String::new());
        dismiss_keyboard();
        pending.set(true);
        s.message.set(String::new());
        notice.set("正在验证服务器身份…".into());
        screen.run(|| {
            spawn(async move {
                let result = port::execute("ssh-open", &args).await;
                pending.set(false);
                key.set(String::new());
                match result {
                    Ok(v) if v["ready"] == true => {
                        ready.set(true);
                    }
                    Ok(v) if v["key"].is_string() => {
                        key.set(shown(&v["key"]));
                        notice.set("首次连接此服务器。请向管理员核对主机指纹，确认后继续。".into());
                        return;
                    }
                    Ok(v) if v["password"] == true => {
                        notice.set("服务器要求密码，请重新输入。".into());
                        return;
                    }
                    _ => {
                        notice.set("连接失败，请检查内网、登录信息和主机密钥。".into());
                        return;
                    }
                }
                while ready.get_untracked() {
                    timer(Duration::from_millis(100)).await;
                    let Ok(v) = port::execute("ssh-read", "").await else {
                        break;
                    };
                    if let Some(api) = term.api::<TerminalApi>() {
                        if let Ok(bytes) = STANDARD.decode(v["data"].as_str().unwrap_or("")) {
                            if !bytes.is_empty() {
                                api.write_bytes(&bytes);
                            }
                        }
                    }
                    if v["closed"] == true {
                        break;
                    }
                }
                ready.set(false);
                notice.set("终端连接已结束。".into());
            })
        });
    };
    view()
        .flex_1()
        .p_3()
        .child(dynamic(move || {
            if ready.get() {
                return view()
                    .flex_1()
                    .gap_2()
                    .child(title(format!("{}@{}", user.get(), host.get())))
                    .child(
                        terminal()
                            .font_family("monospace")
                            .component_ref(&term)
                            .flex_1()
                            .on_data(move |data: &SharedString| send("ssh-write", data.to_string()))
                            .on_resize(move |event: &TerminalEvent| {
                                if let TerminalEvent::Resize(cols, rows) = event {
                                    if *cols > 0 && *rows > 0 {
                                        send("ssh-resize", json!([cols, rows]).to_string());
                                    }
                                }
                            }),
                    )
                    .child(choices(vec![
                        action("Esc", false, || send("ssh-write", "\x1b".into())),
                        action("Tab", false, || send("ssh-write", "\t".into())),
                        action("Ctrl+C", false, || send("ssh-write", "\x03".into())),
                        action("断开", true, move || {
                            s.back();
                        }),
                    ]))
                    .into_element();
            }
            scroll()
                .keyboard_taps(KeyboardTaps::Handled)
                .flex_1()
                .child(
                    card()
                        .gap_3()
                        .p_4()
                        .child(title(host.get()))
                        .child(form(user, "用户名", "登录名", false))
                        .child(dynamic(move || {
                            key.get()
                                .is_empty()
                                .then(|| form(port, "端口", "22", false))
                        }))
                        .child(form(password, "密码", "可选", true))
                        .child(
                            text(move || notice.get())
                                .text_color(rgb(MUTED))
                                .text_size(px(14.)),
                        )
                        .child(dynamic(move || {
                            let fp = key.get();
                            view()
                                .gap_3()
                                .child((!fp.is_empty()).then(|| {
                                    text(fp.clone()).selectable(true).text_color(rgb(INK))
                                }))
                                .child(if pending.get() {
                                    view()
                                        .flex_row()
                                        .gap_2()
                                        .justify_center()
                                        .items_center()
                                        .py_3()
                                        .child(spinner(TEAL))
                                        .child(note("正在连接"))
                                        .into_element()
                                } else {
                                    action(
                                        if fp.is_empty() {
                                            "连接"
                                        } else {
                                            "已核对指纹并信任"
                                        },
                                        true,
                                        connect,
                                    )
                                })
                        })),
                )
                .into_element()
        }))
        .into_element()
}

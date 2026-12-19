use super::*;
use pixiu_core::local_rules::{Group, Groups, Target};

// Keep the displayed version until the host has persisted and applied the
// entire change. Desktop shares the file with the CLI, so include the base.
pub fn update(s: State, leave: bool, edit: impl FnOnce(&mut Groups) -> anyhow::Result<()>) {
    let result = s.groups.with_untracked(|loaded| -> anyhow::Result<String> {
        let Some(before) = loaded else {
            anyhow::bail!("请先加载本机规则组")
        };
        let mut next = before.clone();
        edit(&mut next)?;
        if PHONE {
            next.json()
        } else {
            Ok(serde_json::to_string(&(before, next))?)
        }
    });
    match result {
        Ok(raw) if leave => s.submit("save-local-rules", &raw),
        Ok(raw) => s.call("save-local-rules", &raw),
        Err(e) => s.fail(e),
    }
}

pub fn list(s: State) -> AnyElement {
    view()
        .gap_3()
        .child(dynamic(move || {
            let profile = Profile::parse(&s.profile.get()).ok();
            let mode = profile.as_ref().and_then(|p| p.0["mode"].as_str());
            match mode {
                Some("global" | "direct") => {
                    note("当前模式会跳过规则组。切回规则模式后，已启用的组会自动生效。")
                }
                _ => note("只保存在本机，切换订阅后仍保留。按从上到下的顺序匹配，优先于订阅规则。"),
            }
        }))
        .child(dynamic(move || {
            s.groups.with(|loaded| {
                loaded.as_ref().map(|groups| {
                    let count = groups.enabled();
                    let total = groups.0.len();
                    let mut actions = vec![action("新建规则组", true, move || {
                        s.open(EditGroup(None))
                    })];
                    if total > 1 {
                        let enable = count < total;
                        actions.push(action(
                            if enable {
                                "全部启用"
                            } else {
                                "全部停用"
                            },
                            false,
                            move || {
                                update(s, false, |groups| {
                                    for g in &mut groups.0 {
                                        g.enabled = enable;
                                    }
                                    Ok(())
                                })
                            },
                        ));
                    }
                    view()
                        .gap_3()
                        .child(choices(actions))
                        .child((total == 0).then(|| {
                            empty(
                                "route",
                                "还没有临时规则组",
                                "输入一个或多个域名，就能一起直连、代理或拦截。",
                            )
                        }))
                        .child((total > 0).then(|| title(format!("已启用 {count} 组"))))
                        .children(
                            groups
                                .0
                                .iter()
                                .enumerate()
                                .map(|(i, g)| group_card(s, i, g)),
                        )
                })
            })
        }))
        .into_element()
}

fn group_card(s: State, i: usize, g: &Group) -> AnyElement {
    let (name, key) = match g.target {
        Target::Direct => ("直连", "world"),
        Target::Proxy => ("代理", "route"),
        Target::Reject => ("拦截", "x"),
    };
    let scope = if g.exact {
        "精确匹配"
    } else {
        "含子域名"
    };
    let action = if g.enabled { "off" } else { "on" };
    card()
        .child(row(
            key,
            &g.domains[0],
            format!("{name} · {scope} · {} 个域名", g.domains.len()),
            switch(g.enabled),
            move || update(s, false, |groups| groups.change(i, action)),
        ))
        .child(line())
        .child(
            view()
                .flex_row()
                .items_center()
                .px_3()
                .gap_2()
                .child(view().flex_1().child(note(if i == 0 {
                    "优先匹配".to_owned()
                } else {
                    format!("顺序 {}", i + 1)
                })))
                .child((i > 0).then(|| {
                    glyph("up", "置顶规则组", move || {
                        update(s, false, |groups| groups.change(i, "first"))
                    })
                }))
                .child(glyph("settings", "编辑规则组", move || {
                    s.open(EditGroup(Some(i)))
                }))
                .child(glyph("trash", "删除规则组", move || {
                    s.open(Confirm("remove-group", i.to_string()))
                })),
        )
        .into_element()
}

pub fn editor(s: State, index: Option<usize>) -> AnyElement {
    let original = s
        .groups
        .with_untracked(|groups| groups.as_ref()?.0.get(index?).cloned());
    let domains = signal(
        original
            .as_ref()
            .map(|g| g.domains.join("\n"))
            .unwrap_or_default(),
    );
    let target = signal(original.as_ref().map_or(Target::Direct, |g| g.target));
    let exact = signal(original.as_ref().is_some_and(|g| g.exact));
    let enabled = signal(original.as_ref().is_none_or(|g| g.enabled));
    view()
        .gap_3()
        .child(title("域名"))
        .child(
            input()
                .multiline(true)
                .placeholder("example.com\napi.example.org")
                .value(move || domains.get())
                .on_change(move |v: &str| domains.set(v.into()))
                .h(px(96.))
                .p_3()
                .text_size(px(15.))
                .text_color(rgb(INK))
                .border_1()
                .border_color(rgb(0xc8d9d4))
                .bg(rgb(WHITE))
                .rounded(px(12.)),
        )
        .child(note("每行一个，也可用逗号分隔。首个域名用作组名。"))
        .child(dynamic(move || {
            segment(vec![
                ("含子域名", !exact.get(), Box::new(move || exact.set(false))),
                ("精确匹配", exact.get(), Box::new(move || exact.set(true))),
            ])
        }))
        .child(title("匹配后使用"))
        .child(dynamic(move || {
            segment(vec![
                (
                    "直连",
                    target.get() == Target::Direct,
                    Box::new(move || target.set(Target::Direct)),
                ),
                (
                    "代理",
                    target.get() == Target::Proxy,
                    Box::new(move || target.set(Target::Proxy)),
                ),
                (
                    "拦截",
                    target.get() == Target::Reject,
                    Box::new(move || target.set(Target::Reject)),
                ),
            ])
        }))
        .child(dynamic(move || {
            (target.get() == Target::Proxy).then(|| note("跟随当前 Mihomo 代理组的出口。"))
        }))
        .child(card().child(dynamic(move || {
            row(
                "power",
                "启用规则组",
                "",
                switch(enabled.get()),
                move || enabled.update(|v| *v = !*v),
            )
        })))
        .child(action("保存规则组", true, move || {
            update(s, true, |groups| {
                let group = Group::new(
                    &domains.get_untracked(),
                    target.get_untracked(),
                    exact.get_untracked(),
                    enabled.get_untracked(),
                )?;
                if let Some(i) = index {
                    anyhow::ensure!(i < groups.0.len(), "规则组已变更，请返回并刷新");
                    groups.0[i] = group;
                } else {
                    groups.0.insert(0, group);
                }
                Ok(())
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
    fn LocalPicker() -> impl IntoElement {
        app_window().id("main").content(|| {
            let s = State::new();
            provide_context(s);
            s.groups.set(Some(Groups(vec![
                Group::new("a.example b.example", Target::Proxy, false, true).unwrap(),
                Group::new("news.example", Target::Direct, true, true).unwrap(),
            ])));
            dynamic(move || match s.page.get() {
                EditGroup(index) => editor(s, index),
                _ => list(s),
            })
        })
    }

    #[test]
    fn local_group_picker_and_editor() {
        let mut app = Headless::start(EngineConfig::new(Root::of::<LocalPicker>())).unwrap();
        app.wait_for("已启用 2 组").unwrap();
        app.wait_for("role:button[a.example]").unwrap();
        app.wait_for("role:button[news.example]").unwrap();
        app.wait_for("全部停用").unwrap();
        app.press("role:button[新建规则组]").unwrap();
        app.press("role:button[精确匹配]").unwrap();
        app.press("role:button[代理]").unwrap();
        app.wait_for("跟随当前 Mihomo 代理组的出口。").unwrap();
        app.press("role:button[启用规则组]").unwrap();
        app.wait_for("保存规则组").unwrap();
    }
}

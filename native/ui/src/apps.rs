use super::*;
use nsh_core::element::ImageSrc;
use std::collections::HashSet;

pub fn save(s: State) -> AnyElement {
    let name = signal(String::new());
    card()
        .p_4()
        .gap_3()
        .child(title("保存当前应用分流"))
        .child(note(
            "在此账户下保存当前模式和所选应用。以后点选情景即可切换。",
        ))
        .child(field(name, "情景名称", false))
        .child(action("确认保存", true, move || {
            let value = name.get_untracked();
            let value = value.trim();
            if !(1..=24).contains(&value.chars().count()) {
                s.fail("情景名称需要 1 至 24 个字符");
            } else {
                s.submit("apps-save", value);
            }
        }))
        .into_element()
}

fn summary(mode: &str, count: usize) -> String {
    match mode {
        "INCLUDE" => format!("仅包含 {count} 个应用"),
        "EXCLUDE" => format!("排除 {count} 个应用"),
        _ => "全部应用".into(),
    }
}

fn scenes(s: State, filter: &Value) -> AnyElement {
    let scenes = filter["scenes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    card()
        .child(
            view()
                .p_3()
                .flex_row()
                .items_center()
                .gap_2()
                .child(view().flex_1().child(title("快捷情景")))
                .child(action("保存当前", false, move || {
                    let empty = s.data.with_untracked(|v| {
                        let filter = &v["appFilter"];
                        filter["mode"] != "OFF"
                            && filter["selected"].as_array().is_none_or(Vec::is_empty)
                    });
                    if empty {
                        s.fail("请先选择应用");
                    } else {
                        s.open(SaveScene);
                    }
                })),
        )
        .child(scenes.is_empty().then(|| {
            view()
                .px_3()
                .pb_3()
                .child(note("保存常用组合，例如办公或旅行。"))
        }))
        .children(scenes.iter().map(|scene| {
            let name = shown(&scene["name"]);
            let remove = name.clone();
            let active = scene["active"] == true;
            let detail = summary(
                scene["mode"].as_str().unwrap_or_default(),
                scene["count"].as_u64().unwrap_or(0) as usize,
            );
            view().child(line()).child(
                view()
                    .flex_row()
                    .items_center()
                    .pr_2()
                    .child(view().flex_1().child(row(
                        "folder",
                        name.clone(),
                        detail,
                        if active {
                            icon("ok", TEAL, 20.)
                        } else {
                            icon("next", MUTED, 18.)
                        },
                        move || s.call("apps-use", &name),
                    )))
                    .child(glyph("trash", "删除情景", move || {
                        s.open(Confirm("apps-delete", remove.clone()))
                    })),
            )
        }))
        .into_element()
}

pub fn list(s: State) -> AnyElement {
    view()
        .gap_3()
        .child(dynamic(move || {
            s.data.with(|v| {
                let filter = &v["appFilter"];
                let mode = filter["mode"].as_str()?;
                Some(
                    view()
                        .gap_3()
                        .child(scenes(s, filter))
                        .child(segment(vec![
                            (
                                "全部",
                                mode == "OFF",
                                Box::new(move || s.call("apps-mode", "OFF")),
                            ),
                            (
                                "排除",
                                mode == "EXCLUDE",
                                Box::new(move || s.call("apps-mode", "EXCLUDE")),
                            ),
                            (
                                "仅包含",
                                mode == "INCLUDE",
                                Box::new(move || s.call("apps-mode", "INCLUDE")),
                            ),
                        ]))
                        .child(if mode == "OFF" {
                            note("全部应用经过 VPN。切换模式可单独选择应用。")
                        } else {
                            let count = filter["selected"].as_array().map_or(0, Vec::len);
                            if count == 0 {
                                note("尚未选择应用，当前仍由 VPN 接管全部应用。")
                            } else {
                                note(format!("当前{}", summary(mode, count)))
                            }
                        }),
                )
            })
        }))
        .child(dynamic(move || {
            s.data
                .with(|v| matches!(v["appFilter"]["mode"].as_str(), Some("EXCLUDE" | "INCLUDE")))
                .then(|| field(s.query, "搜索应用或包名", false))
        }))
        .child(dynamic(move || {
            let q = s.query.get().trim().to_lowercase();
            s.data.with(|v| {
                let filter = &v["appFilter"];
                if !matches!(filter["mode"].as_str(), Some("EXCLUDE" | "INCLUDE")) {
                    return None;
                }
                let selected: HashSet<_> = filter["selected"]
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let rows = v["apps"]
                    .as_array()?
                    .iter()
                    .filter_map(|app| {
                        let id = app["id"].as_str()?;
                        let name = app["name"].as_str()?;
                        if !q.is_empty()
                            && !name.to_lowercase().contains(&q)
                            && !id.to_lowercase().contains(&q)
                        {
                            return None;
                        }
                        let on = selected.contains(id);
                        let id = id.to_owned();
                        let leading = match app["icon"].as_str() {
                            Some(uri) => image(ImageSrc::from(uri.to_owned()))
                                .w(px(36.))
                                .h(px(36.))
                                .into_element(),
                            None => chip("computer"),
                        };
                        Some(leading_row(
                            leading,
                            name.to_owned(),
                            id.clone(),
                            switch(on),
                            move || s.call("apps-toggle", &id),
                        ))
                    })
                    .collect::<Vec<_>>();
                Some(
                    card()
                        .child(
                            rows.is_empty().then(|| {
                                empty("computer", "没有匹配的应用", "请检查应用名称或包名。")
                            }),
                        )
                        .children(rows),
                )
            })
        }))
        .into_element()
}

use super::*;
use nsh_core::element::View;

pub fn card() -> View {
    view()
        .bg(rgb(WHITE))
        .rounded(px(16.))
        .border_1()
        .border_color(rgb(LINE))
        .overflow_hidden()
}
pub fn line() -> View {
    view().h(px(1.)).bg(rgb(LINE))
}
pub fn title(label: impl Into<String>) -> AnyElement {
    text(label.into())
        .text_color(rgb(INK))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .into_element()
}
pub fn note(label: impl Into<String>) -> AnyElement {
    text(label.into())
        .text_color(rgb(MUTED))
        .text_size(px(13.))
        .into_element()
}
pub fn chip(key: &str) -> AnyElement {
    view()
        .rounded(px(11.))
        .bg(rgb(SOFT))
        .p_2()
        .child(icon(key, TEAL, 19.))
        .into_element()
}
pub fn spinner(color: u32) -> AnyElement {
    view()
        .w(px(16.))
        .h(px(16.))
        .animate_spin()
        .child(icon("spinner", color, 16.))
        .into_element()
}

// Bind a control to the request it launched, even when several controls
// share an operation (for example, every row in a list of apps).
fn feedback(f: impl Fn() + 'static) -> (impl Fn() -> bool + Copy, impl Fn()) {
    let s = use_context::<State>().expect("Pixiu shell");
    let started = signal(0u64);
    let busy =
        move || started.get() != 0 && started.get() == s.serial.get() && s.pending.get().is_some();
    let press = move || {
        let previous = s.serial.get_untracked();
        f();
        let ticket = s.serial.get_untracked();
        if ticket != previous {
            started.try_set(ticket);
        }
    };
    (busy, press)
}

fn indicator(busy: impl Fn() -> bool + Copy + 'static, color: u32) -> AnyElement {
    dynamic(move || {
        busy().then(|| {
            view()
                .test_id("action-loading")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .items_center()
                .justify_center()
                .child(spinner(color))
        })
    })
    .into_element()
}

pub fn node_test(s: State, name: String) -> AnyElement {
    dynamic(move || {
        let result = s.delays.with(|results| results.get(&name).cloned());
        let label = match &result {
            Some(value) => format!("测试节点 {name} · {value}"),
            None => format!("测试节点 {name}"),
        };
        let result = result.unwrap_or_else(|| "测试".into());
        let failed = result.ends_with("超时") || result == "失败";
        let target = name.clone();
        let (busy, press) = feedback(move || {
            if cfg!(target_os = "ios") && !s.connected() {
                s.fail("请先在总览连接内网");
            } else {
                s.call("test-node", &target)
            }
        });
        button()
            .busy(busy)
            .disabled(busy)
            .accessibility_label(label)
            .rounded(px(11.))
            .bg(rgb(SOFT))
            .py_3()
            .px_2()
            .active(|v| v.opacity(0.62))
            .on_press(press)
            .child(
                text(result)
                    .style_when(busy, |v| v.opacity(0.))
                    .text_color(rgb(if failed { 0xb03c38 } else { TEAL }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.)),
            )
            .child(indicator(busy, TEAL))
    })
    .into_element()
}

pub fn glyph(key: &str, label: &'static str, f: impl Fn() + 'static) -> AnyElement {
    let (busy, press) = feedback(f);
    button()
        .busy(busy)
        .disabled(busy)
        .accessibility_label(label)
        .bg(rgb(WHITE))
        .rounded(px(20.))
        .p(px(10.))
        .hover(|v| v.bg(rgb(SOFT)))
        .active(|v| v.opacity(0.62))
        .on_press(press)
        .child(
            view()
                .style_when(busy, |v| v.opacity(0.))
                .child(icon(key, INK, 19.)),
        )
        .child(indicator(busy, TEAL))
        .into_element()
}
pub fn action(label: impl Into<String>, primary: bool, f: impl Fn() + 'static) -> AnyElement {
    let label = label.into();
    let (busy, press) = feedback(f);
    let color = if primary { WHITE } else { TEAL };
    button()
        .busy(busy)
        .disabled(busy)
        .accessibility_label(label.clone())
        .bg(rgb(if primary { TEAL } else { SOFT }))
        .rounded(px(11.))
        .items_center()
        .px_4()
        .py_3()
        .on_press(press)
        .hover(|v| v.opacity(0.87))
        .active(|v| v.opacity(0.64))
        .focus_visible(|v| v.border_2().border_color(rgb(0x40977d)))
        .child(
            text(label)
                .style_when(busy, |v| v.opacity(0.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .text_color(rgb(color)),
        )
        .child(indicator(busy, color))
        .into_element()
}
pub fn choices(items: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .children(items)
        .into_element()
}
pub fn segment(items: Vec<(&'static str, bool, Box<dyn Fn()>)>) -> AnyElement {
    view()
        .flex_row()
        .bg(rgb(0xe2ebe8))
        .rounded(px(13.))
        .p_1()
        .gap_1()
        .children(items.into_iter().map(|(label, active, f)| {
            let (busy, press) = feedback(f);
            button()
                .busy(busy)
                .disabled(busy)
                .accessibility_label(label)
                .flex_1()
                .items_center()
                .rounded(px(10.))
                .py(px(10.))
                .on_press(press)
                .bg(rgb(if active { WHITE } else { 0xe2ebe8 }))
                .active(|v| v.opacity(0.6))
                .child(
                    text(label)
                        .style_when(busy, |v| v.opacity(0.))
                        .text_color(rgb(if active { TEAL } else { MUTED }))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(indicator(busy, TEAL))
        }))
        .into_element()
}
pub fn row(
    key: &str,
    label: impl Into<String>,
    detail: impl Into<String>,
    end: AnyElement,
    f: impl Fn() + 'static,
) -> AnyElement {
    leading_row(chip(key), label, detail, end, f)
}
pub fn leading_row(
    leading: AnyElement,
    label: impl Into<String>,
    detail: impl Into<String>,
    end: AnyElement,
    f: impl Fn() + 'static,
) -> AnyElement {
    let label = label.into();
    let detail = detail.into();
    let (busy, press) = feedback(f);
    button()
        .busy(busy)
        .disabled(busy)
        .w(relative(1.))
        .accessibility_label(label.clone())
        .flex_row()
        .gap_3()
        .items_center()
        .p_4()
        .style_when(compact, |v| v.p_3())
        .hover(|v| v.bg(rgb(0xf6faf8)))
        .active(|v| v.bg(rgb(SOFT)))
        .on_press(press)
        .child(leading)
        .child(
            view()
                .flex_1()
                .gap_1()
                .child(
                    text(label)
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                        .number_of_lines(2),
                )
                .child((!detail.is_empty()).then(|| {
                    text(detail)
                        .text_size(px(13.))
                        .text_color(rgb(MUTED))
                        .number_of_lines(2)
                })),
        )
        .child(
            view()
                .min_w(px(18.))
                .items_center()
                .child(view().style_when(busy, |v| v.opacity(0.)).child(end))
                .child(indicator(busy, TEAL)),
        )
        .into_element()
}
pub fn link(
    s: State,
    target: Page,
    label: impl Into<String>,
    detail: impl Into<String>,
) -> AnyElement {
    row(
        target.info().1,
        label,
        detail,
        icon("next", MUTED, 18.),
        move || s.open(target.clone()),
    )
}
pub fn switch(on: bool) -> AnyElement {
    view()
        .flex_row()
        .w(px(40.))
        .p(px(3.))
        .rounded(px(14.))
        .bg(rgb(if on { TEAL } else { 0xc4d0cf }))
        .child(on.then(|| view().flex_1()))
        .child(view().bg(rgb(WHITE)).rounded(px(10.)).w(px(18.)).h(px(18.)))
        .into_element()
}
pub fn field(val: Signal<String>, label: &'static str, secret: bool) -> AnyElement {
    input()
        .placeholder(label)
        .value(move || val.get())
        .on_change(move |v: &str| val.set(v.into()))
        .masked(secret)
        .text_size(px(15.))
        .text_color(rgb(INK))
        .bg(rgb(WHITE))
        .border_1()
        .border_color(rgb(0xc8d9d4))
        .p_3()
        .rounded(px(10.))
        .into_element()
}
pub fn form(
    val: Signal<String>,
    label: &'static str,
    hint: &'static str,
    secret: bool,
) -> AnyElement {
    view()
        .gap_2()
        .child(note(label))
        .child(field(val, hint, secret))
        .into_element()
}
pub fn empty(key: &str, heading: &str, help: &str) -> AnyElement {
    view()
        .py_6()
        .px_5()
        .gap_2()
        .items_center()
        .child(chip(key))
        .child(title(heading))
        .child(note(help))
        .into_element()
}
pub fn info(label: &str, value: impl Into<String>) -> AnyElement {
    view()
        .flex_row()
        .gap_3()
        .py_2()
        .child(view().w(px(88.)).child(note(label)))
        .child(
            text(value.into())
                .flex_1()
                .selectable(true)
                .text_color(rgb(INK))
                .text_size(px(14.)),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    #[component]
    fn PendingActions() -> impl IntoElement {
        app_window().id("main").content(|| {
            let s = State::new();
            provide_context(s);
            view()
                .children(["one", "two"].map(|label| {
                    view().test_id(label).child(action(label, true, move || {
                        s.serial.update(|n| *n += 1);
                        s.pending.set(Some("apply"));
                    }))
                }))
                .child(action("finish", false, move || s.pending.set(None)))
        })
    }

    #[test]
    fn only_the_pressed_button_spins_until_completion() {
        let mut app = Headless::start(EngineConfig::new(Root::of::<PendingActions>())).unwrap();
        app.wait_for("role:button[two]").unwrap();
        app.press("role:button[two]").unwrap();
        app.wait_for("id:two >> id:action-loading").unwrap();
        assert_eq!(app.screen().count("id:action-loading").unwrap(), 1);
        app.press("role:button[finish]").unwrap();
        app.wait_for_gone("id:action-loading", Duration::from_secs(2))
            .unwrap();
    }
}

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
pub fn glyph(key: &str, label: &'static str, f: impl Fn() + 'static) -> AnyElement {
    button()
        .accessibility_label(label)
        .bg(rgb(WHITE))
        .rounded(px(20.))
        .p(px(10.))
        .hover(|v| v.bg(rgb(SOFT)))
        .active(|v| v.opacity(0.62))
        .on_press(f)
        .child(icon(key, INK, 19.))
        .into_element()
}
pub fn action(label: impl Into<String>, primary: bool, f: impl Fn() + 'static) -> AnyElement {
    let label = label.into();
    button()
        .accessibility_label(label.clone())
        .bg(rgb(if primary { TEAL } else { SOFT }))
        .rounded(px(11.))
        .items_center()
        .px_4()
        .py_3()
        .on_press(f)
        .hover(|v| v.opacity(0.87))
        .active(|v| v.opacity(0.64))
        .focus_visible(|v| v.border_2().border_color(rgb(0x40977d)))
        .child(
            text(label)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .text_color(rgb(if primary { WHITE } else { TEAL })),
        )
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
            button()
                .flex_1()
                .items_center()
                .rounded(px(10.))
                .py(px(10.))
                .on_press(f)
                .bg(rgb(if active { WHITE } else { 0xe2ebe8 }))
                .active(|v| v.opacity(0.6))
                .child(
                    text(label)
                        .text_color(rgb(if active { TEAL } else { MUTED }))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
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
    let label = label.into();
    let detail = detail.into();
    button()
        .w(relative(1.))
        .accessibility_label(label.clone())
        .flex_row()
        .gap_3()
        .items_center()
        .p_4()
        .style_when(compact, |v| v.p_3())
        .hover(|v| v.bg(rgb(0xf6faf8)))
        .active(|v| v.bg(rgb(SOFT)))
        .on_press(f)
        .child(chip(key))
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
        .child(end)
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

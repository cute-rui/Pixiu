//! The tray and window share the same busy state and control path.
use super::State;
use nsh_core::element::{
    ImageSrc,
    desktop::{MenuItem, current_window, quit, set_tray, tray},
};
use nsh_core::prelude::effect;

fn icon() -> ImageSrc {
    // Two linked paths, drawn at 2x the panel's 16px size.
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let glyph = match y {
                5..=9 => (7..=21).contains(&x),
                10..=15 => (7..=11).contains(&x) || (20..=24).contains(&x),
                16..=20 => (7..=21).contains(&x),
                21..=26 => (7..=11).contains(&x),
                _ => false,
            };
            let pixel: [u8; 4] = if glyph {
                [150, 234, 217, 255]
            } else if (3..29).contains(&x) || (3..29).contains(&y) {
                [18, 44, 67, 255]
            } else {
                [0; 4]
            };
            rgba.extend(pixel);
        }
    }
    ImageSrc::rgba(32, 32, rgba)
}

pub(super) fn install(s: State) {
    let window = current_window();
    effect(move || {
        let window = window.clone();
        let busy = s.pending.get().is_some();
        let action = move |label, op| {
            MenuItem::new(label)
                .disabled(busy)
                .on_select(move || s.call(op, ""))
        };
        let node = s.netbird_exit().unwrap_or_else(|| s.selected.get());
        let tip = if node.is_empty() {
            "Pixiu".to_owned()
        } else {
            format!("Pixiu · {node}")
        };
        set_tray(tray().icon(icon()).tooltip(tip).menu([
            MenuItem::new("显示 Pixiu").on_select(move || window.focus()),
            MenuItem::separator(),
            action("连接 NetBird", "up"),
            action("断开 NetBird", "down"),
            action("延长会话", "extend"),
            MenuItem::separator(),
            action("启动 Mihomo", "start"),
            action("停止 Mihomo", "stop"),
            action("清除 DNS 缓存", "flush"),
            MenuItem::separator(),
            MenuItem::new("退出界面，保留服务").on_select(quit),
        ]));
    });
}

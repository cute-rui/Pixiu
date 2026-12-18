use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn open_control_surfaces() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<pixiu_ui::App>())).unwrap();
    app.wait_for("出口流量").unwrap();
    app.wait_for("系统内存").unwrap();
    app.wait_for("系统 CPU").unwrap();
    app.wait_for_gone("采样中", std::time::Duration::from_secs(5))
        .unwrap();
    for (button, title) in [
        ("出口", "添加节点"),
        ("分流", "转发模式"),
        ("设置", "网络账户"),
        ("总览", "出口流量"),
    ] {
        app.press(&format!("role:button[{button}]")).unwrap();
        app.wait_for(title).unwrap();
        if button == "总览" {
            app.wait_for("系统内存").unwrap();
            app.wait_for_gone("采样中", std::time::Duration::from_secs(5))
                .unwrap();
        }
        if button == "设置" {
            app.wait_for("role:button[检查更新]").unwrap();
            app.wait_for(pixiu_core::release::VERSION).unwrap();
        }
        app.wait_for_gone("正在加载", std::time::Duration::from_secs(4))
            .unwrap();
    }
}

#[test]
fn rejects_an_invalid_proxy_before_contacting_the_daemon() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<pixiu_ui::App>())).unwrap();
    app.wait_for("出口流量").unwrap();
    app.wait_for("DNS  ·  1.1.1.1").unwrap();
    app.press("role:button[出口]").unwrap();
    app.wait_for("添加节点").unwrap();
    app.press("role:button[添加节点]").unwrap();
    app.wait_for("role:button[仅使用 IPv4]").unwrap();
    app.press("role:button[仅使用 IPv4]").unwrap();
    app.wait_for("保存节点").unwrap();
    app.press("role:button[保存节点]").unwrap();
    app.wait_for("节点名称无效").unwrap();
}

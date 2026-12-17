use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn open_control_surfaces() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<pixiu_ui::App>())).unwrap();
    app.wait_for("流量路径").unwrap();
    app.wait_for("已刷新").unwrap();
    for (button, title) in [
        ("节点", "新增节点"),
        ("分流", "Mihomo 配置"),
        ("工具", "NetBird 管理"),
        ("总览", "流量路径"),
    ] {
        app.press(&format!("role:button[{button}]")).unwrap();
        app.wait_for(title).unwrap();
    }
}

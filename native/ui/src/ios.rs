//! The view and pending replies each have one owner in the Swift coordinator.
use nsh_engine::HostCall;
use nsh_platform_ios::AppView;
use objc2::MainThreadMarker;
use objc2_core_foundation::CGRect;
use std::ffi::{CStr, CString, c_char, c_void};

#[unsafe(no_mangle)]
pub extern "C" fn pixiuNew(
    id: u64,
    handler: extern "C" fn(u64, *const c_char, *mut HostCall),
) -> *mut AppView {
    let mtm = MainThreadMarker::new().expect("UIKit thread");
    let view = AppView::new(mtm, CGRect::ZERO, Default::default());
    view.host().handle("pixiu", move |mut call| {
        let msg = CString::new(call.take_data().to_string()).unwrap_or_default();
        handler(id, msg.as_ptr(), Box::into_raw(Box::new(call)));
    });
    view.run(crate::mobile_root());
    Box::into_raw(Box::new(view))
}

// SAFETY: the host owns the AppView until pixiuDrop. The UIView is borrowed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pixiuView(app: *mut AppView) -> *mut c_void {
    std::ptr::from_ref(unsafe { &*app }.view())
        .cast_mut()
        .cast()
}

// SAFETY: called on the main thread while the coordinator owns the AppView.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pixiuConnection(app: *mut AppView, json: *const c_char) {
    let raw = unsafe { CStr::from_ptr(json) }.to_bytes();
    if let Ok(event) = serde_json::from_slice(raw) {
        let _ = unsafe { &*app }.host().send("pixiu", event);
    }
}

// SAFETY: Swift returns the call exactly once, with a temporary NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pixiuAnswer(call: *mut HostCall, json: *const c_char) {
    let call = unsafe { Box::from_raw(call) };
    if json.is_null() {
        call.reject("操作未完成，请检查 VPN 状态和配置");
        return;
    }
    let raw = unsafe { CStr::from_ptr(json) }.to_bytes();
    call.reply(serde_json::from_slice(raw).map_err(|e| e.to_string()));
}

// SAFETY: the Swift coordinator drops its sole handle from dismantleUIView.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pixiuDrop(app: *mut AppView) {
    drop(unsafe { Box::from_raw(app) });
}

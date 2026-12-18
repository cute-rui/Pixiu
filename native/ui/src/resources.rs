use super::*;
use pixiu_core::resources::{Usage, mib, percent};

// The mobile hosts return cumulative counters. Measure the interval between
// actual samples, including when the UI thread or the app was suspended.
#[cfg(any(target_os = "ios", target_os = "android", test))]
fn mobile_usage(previous: &Value, now: &Value) -> Usage {
    let delta = |key: &str| now[key].as_u64()?.checked_sub(previous[key].as_u64()?);
    let ratio = |busy, total, cores: u64| {
        let capacity = delta(total)?.checked_mul(cores)?;
        let elapsed = delta(busy)?;
        (capacity > 0).then(|| (100. * elapsed as f64 / capacity as f64).min(100.))
    };
    let cores = now["cores"].as_u64().unwrap_or(0);
    Usage {
        used: now["used"].as_u64().unwrap_or(0),
        total: now["total"].as_u64().unwrap_or(0),
        cores: cores as usize,
        cpu: ratio("busyTicks", "totalTicks", 1),
        process_bytes: now["processBytes"].as_u64(),
        process_cpu: ratio("processMs", "uptimeMs", cores),
    }
}

async fn sample(display: Signal<(Option<Usage>, bool)>) {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let mut previous = Value::Null;
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let mut monitor = pixiu_core::resources::desktop::Monitor::default();
    let mut first = true;
    loop {
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let usage = {
            let now = port::execute("resources", "").await.unwrap_or_default();
            let usage = mobile_usage(&previous, &now);
            previous = now;
            usage
        };
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        let usage = {
            let Ok((next, usage)) = blocking(move || {
                let usage = monitor.read(Some(std::process::id()));
                (monitor, usage)
            })
            .await
            else {
                display.set((Some(Usage::default()), false));
                return;
            };
            monitor = next;
            usage
        };
        display.set((Some(usage), first));
        timer(Duration::from_secs(if first { 1 } else { 4 })).await;
        first = false;
    }
}

fn meter(key: &str, label: &str, value: Option<f64>, detail: String, loading: bool) -> AnyElement {
    let color = if key == "cpu" { 0x347492 } else { TEAL };
    view()
        .style_when(wide, |v| v.flex_1())
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(icon(key, color, 17.))
                .child(title(label))
                .child(view().flex_1())
                .child(if loading {
                    note("采样中")
                } else {
                    text(percent(value))
                        .text_color(rgb(color))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.))
                        .into_element()
                }),
        )
        .child(
            view()
                .h(px(5.))
                .rounded(px(3.))
                .bg(rgb(PAPER))
                .overflow_hidden()
                .child(value.filter(|n| n.is_finite() && *n > 0.).map(|n| {
                    view()
                        .h(px(5.))
                        .rounded(px(3.))
                        .bg(rgb(color))
                        .w(relative((n / 100.).clamp(0., 1.) as f32))
                })),
        )
        .child(note(detail))
        .into_element()
}

pub fn panel() -> AnyElement {
    // This task belongs to the dashboard. Navigating away drops the sampler
    // and its baseline, so returning never averages across an old session.
    let display = signal((None::<Usage>, true));
    while_visible(move || {
        spawn(sample(display));
    });
    card()
        .p_4()
        .style_when(compact, |v| v.p_3())
        .child(dynamic(move || {
            let (snapshot, warming) = display.get();
            let u = snapshot.unwrap_or_default();
            let cores = if u.cores > 0 {
                format!("{} 个逻辑核心", u.cores)
            } else {
                "—".into()
            };
            let (label, cpu, detail) = if ANDROID {
                ("Pixiu CPU", u.process_cpu, cores)
            } else {
                (
                    "系统 CPU",
                    u.cpu,
                    format!("Pixiu {}  ·  {cores}", percent(u.process_cpu)),
                )
            };
            view()
                .gap_4()
                .style_when(wide, |v| v.flex_row().gap(px(32.)))
                .child(meter(
                    "memory",
                    "系统内存",
                    u.memory_percent(),
                    format!("{}  ·  Pixiu {}", u.memory(), mib(u.process_bytes)),
                    snapshot.is_none(),
                ))
                .child(meter("cpu", label, cpu, detail, warming))
        }))
        .into_element()
}

#[test]
fn mobile_samples_normalize_cpu_and_skip_invalid_intervals() {
    let start = json!({"cores":4, "processMs":10, "uptimeMs":500, "totalTicks":10, "busyTicks":3});
    let end = json!({"cores":4, "processMs":1010, "uptimeMs":2500, "totalTicks":110, "busyTicks":28,
                     "used":500, "total":1000, "processBytes":99});
    let first = mobile_usage(&Value::Null, &start);
    assert!(first.cpu.is_none() && first.process_cpu.is_none());
    let usage = mobile_usage(&start, &end);
    assert_eq!(usage.cpu, Some(25.));
    assert_eq!(usage.process_cpu, Some(12.5));
    assert_eq!(usage.process_bytes, Some(99));
    assert_eq!(usage.memory_percent(), Some(50.));
    assert!(mobile_usage(&end, &end).cpu.is_none());
    assert!(mobile_usage(&end, &start).process_cpu.is_none());
    let android = json!({"cores":4,"processMs":10,"uptimeMs":1500});
    assert_eq!(mobile_usage(&start, &android).process_cpu, Some(0.));
    assert!(mobile_usage(&start, &android).cpu.is_none());
}

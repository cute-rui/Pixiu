use super::*;
use nsh_core::element::ImageSrc;

pub fn brand() -> AnyElement {
    svg(ImageSrc::svg_markup(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="17" fill="#123634"/><path fill="#99f0c7" d="M13 15H39L51 27V35L40 46H30V37H36L42 31L35 24H13Z M18 30H27V51H18Z"/></svg>"##))
        .w(px(34.)).h(px(34.)).into_element()
}

pub fn icon(key: &str, color: u32, size: f32) -> AnyElement {
    let path = match key {
        "home" => "M3 11L12 3L21 11V20H15V14H9V20H3Z",
        "mesh" => {
            "M8 6a4 4 0 1 0 8 0a4 4 0 1 0-8 0M3 18a3 3 0 1 0 6 0a3 3 0 1 0-6 0M15 18a3 3 0 1 0 6 0a3 3 0 1 0-6 0M10 10l-3 5M14 10l3 5M9 18h6"
        }
        "world" => "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0M12 2Q4 12 12 22Q20 12 12 2M2 12H22",
        "route" => "M5 21V15Q5 11 9 11H16Q20 11 20 7V3M16 7l4-4 3 4M5 11V3M1 7l4-4 4 4",
        "settings" => {
            "M3 7H8M14 7H21M3 17H12M18 17H21M8 7a3 3 0 1 0 6 0a3 3 0 1 0-6 0M12 17a3 3 0 1 0 6 0a3 3 0 1 0-6 0"
        }
        "spinner" => "M21 12a9 9 0 1 1-9-9",
        "trash" => "M3 6H21M6 6L7 21H17L18 6M9 6V3H15V6M10 10V17M14 10V17",
        "power" => "M12 2V12M6.7 5a9 9 0 1 0 10.6 0",
        "refresh" => "M21 4V10H15M3 20V14H9M20 9A8.5 8.5 0 0 0 4 8M4 15a8.5 8.5 0 0 0 16 1",
        "lock" => "M12 2L21 6V11Q21 18 12 22Q3 18 3 11V6ZM8 12L11 15L16 9",
        "activity" => "M2 12H7L10 4L14 20L17 12H22",
        "memory" => "M2 6H22V16H2ZM6 10V12M10 10V12M14 10V12M18 10V12M5 16V19M9 16V19M15 16V19M19 16V19",
        "cpu" => "M5 5H19V19H5ZM9 9H15V15H9ZM9 2V5M15 2V5M9 19V22M15 19V22M2 9H5M2 15H5M19 9H22M19 15H22",
        "user" => "M8 7a4 4 0 1 0 8 0a4 4 0 1 0-8 0M4 21V19Q4 14 12 14T20 19V21",
        "computer" => "M4 4H20V16H4ZM12 16V20M8 20H16",
        "back" => "M14 5L7 12L14 19",
        "next" => "M10 6L16 12L10 18",
        "ok" => "M4 12L9 17L20 6",
        "plus" => "M4 12H20M12 4V20",
        "x" => "M6 6L18 18M18 6L6 18",
        "down" => "M12 3V20M5 13L12 20L19 13",
        "up" => "M12 21V4M5 11L12 4L19 11",
        "wifi" => "M2 8Q12-1 22 8M5 12Q12 6 19 12M8 16Q12 12 16 16M11 20H13",
        "log" => "M5 2H15L19 6V22H5ZM8 9H15M8 13H16M8 17H13",
        "link" => "M10 8L13 5A5 5 0 0 1 20 12L17 15M14 16L11 19A5 5 0 0 1 4 12L7 9M8 16L16 8",
        "nodes" => "M3 4H21V10H3ZM3 14H21V20H3ZM7 7H8M7 17H8",
        "folder" => "M2 5H9L11 8H22V20H2Z",
        "code" => "M7 7L2 12L7 17M17 7L22 12L17 17M14 3L10 21",
        "dns" => "M12 2L22 7L12 12L2 7ZM2 12L12 17L22 12M2 17L12 22L22 17",
        _ => "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M12 11V16M12 7V7.5",
    };
    let mark = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#{color:06x}" stroke-width="1.85" stroke-linejoin="round" stroke-linecap="round" d="{path}"/></svg>"##
    );
    svg(ImageSrc::svg_markup(&mark))
        .w(px(size))
        .h(px(size))
        .into_element()
}
pub fn landscape() -> AnyElement {
    dynamic(|| {
        // The hills fill the available width. Compensate the sun and route
        // markers so they stay circular as the window changes proportions.
        let (width, height) = if wide() {
            ((window().width.0 - 258.) * 0.78, 198.)
        } else if compact() {
            ((window().width.0 - 24.) * 0.95, 153.)
        } else {
            ((window().width.0 - 32.) * 0.95, 177.)
        };
        let width = width.clamp(1., 710.);
        let scale = (680. * height / (240. * width)).clamp(0.7, 1.8);
        let mut art = include_str!("range.svg").to_owned();
        for r in [123, 94, 70, 49, 4] {
            art = art.replace(
                &format!("rx=\"{r}\""),
                &format!("rx=\"{}\"", r as f32 * scale),
            );
        }
        svg(ImageSrc::svg_markup(&art))
            .absolute()
            .right_0()
            .top_0()
            .h(relative(1.))
            .w(px(width))
    })
    .into_element()
}

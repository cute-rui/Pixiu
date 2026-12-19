//! Listen on the existing loopback controller, independent of the profile's
//! print level. Read only the locally accessible, standard NetBird client log.
use super::*;
use crate::diagnostics::{event, scrub};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    sync::Mutex,
    thread,
    time::Instant,
};

const LIMIT: usize = 4 * 1024 * 1024;
static SESSION: Mutex<Option<Capture>> = Mutex::new(None);

struct Capture {
    id: Instant,
    active: bool,
    events: VecDeque<String>,
    bytes: usize,
    dropped: usize,
}

impl Capture {
    fn push(&mut self, line: String) {
        if line.len() > LIMIT {
            self.dropped += 1;
            return;
        }
        while self.bytes + line.len() > LIMIT || self.events.len() >= 16000 {
            self.bytes -= self.events.pop_front().unwrap().len();
            self.dropped += 1;
        }
        self.bytes += line.len();
        self.events.push_back(line);
    }
}

fn record(id: Instant, line: Option<String>) -> bool {
    let mut lock = SESSION.lock().unwrap();
    let Some(session) = lock.as_mut().filter(|s| s.id == id && s.active) else {
        return false;
    };
    if id.elapsed() >= Duration::from_secs(900) {
        session.active = false;
        session.push(event("Pixiu", "info", "capture stopped"));
        return false;
    }
    if let Some(line) = line {
        session.push(line)
    }
    true
}

fn netbird_log(id: Instant) {
    #[cfg(windows)]
    let path = PathBuf::from(std::env::var_os("PROGRAMDATA").unwrap_or_default())
        .join("Netbird/client.log");
    #[cfg(not(windows))]
    let path = PathBuf::from("/var/log/netbird/client.log");
    let mut pos = None;
    let mut readable = None;
    while record(id, None) {
        let file = fs::File::open(&path).and_then(|file| Ok((file.metadata()?.len(), file)));
        if readable != Some(file.is_ok()) {
            readable = Some(file.is_ok());
            record(
                id,
                Some(event(
                    "NetBird",
                    "info",
                    if file.is_ok() {
                        "reading client.log"
                    } else {
                        "client.log unavailable"
                    },
                )),
            );
        }
        if let Ok((end, mut f)) = file {
            let start = pos.unwrap_or(end);
            let start = if start > end { 0 } else { start }.max(end.saturating_sub(512 * 1024));
            if start < end && f.seek(SeekFrom::Start(start)).is_ok() {
                let mut body = Vec::new();
                if f.take(end - start).read_to_end(&mut body).is_ok() {
                    let complete = body.iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1);
                    for line in String::from_utf8_lossy(&body[..complete]).lines() {
                        let level = if line.contains(" ERRO ") || line.contains("level=error") {
                            "error"
                        } else if line.contains(" WARN ") || line.contains("level=warn") {
                            "warning"
                        } else if line.contains(" DEBG ") || line.contains("level=debug") {
                            "debug"
                        } else {
                            "info"
                        };
                        if !record(id, Some(event("NetBird", level, line))) {
                            return;
                        }
                    }
                    pos = Some(start + complete as u64);
                }
            } else {
                pos = Some(end)
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

impl Desktop {
    fn debug_stream(&self, id: Instant) -> Result<()> {
        let addr: SocketAddr = self.settings.external_controller.parse()?;
        ensure!(addr.ip().is_loopback(), "只支持本地控制器");
        let client = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(2))
            .timeout_read(Duration::from_secs(10))
            .build();
        let response = client
            .get(&format!("http://{addr}/logs?level=debug"))
            .set("Authorization", &format!("Bearer {}", self.secret()?))
            .call()?;
        ensure!(response.status() == 200, "无法订阅日志");
        let mut reader = BufReader::new(response.into_reader());
        while record(id, None) {
            let mut line = String::new();
            if reader.by_ref().take(512 * 1024).read_line(&mut line)? == 0 {
                break;
            }
            if let Ok(row) = serde_json::from_str::<Json>(&line) {
                if let (Some(level), Some(msg)) = (row["type"].as_str(), row["payload"].as_str()) {
                    record(id, Some(event("Mihomo", level, msg)));
                }
            }
        }
        Ok(())
    }

    pub fn debug_capture(&self, action: &str) -> Result<Json> {
        let mut lock = SESSION.lock().unwrap();
        match action {
            "start" => {
                let id = Instant::now();
                let mut session = Capture {
                    id,
                    active: true,
                    events: VecDeque::new(),
                    bytes: 0,
                    dropped: 0,
                };
                session.push(event(
                    "Pixiu",
                    "info",
                    &format!(
                        "capture started · {} · {}",
                        crate::release::VERSION,
                        std::env::consts::OS
                    ),
                ));
                *lock = Some(session);
                thread::spawn(move || netbird_log(id));
                thread::spawn(move || {
                    let Ok(d) = Desktop::open() else { return };
                    let mut waiting = false;
                    while record(id, None) {
                        if d.status().is_ok_and(|v| v.starts_with("running")) {
                            let began = Instant::now();
                            if d.debug_stream(id).is_err()
                                && began.elapsed() < Duration::from_secs(2)
                            {
                                if !waiting {
                                    record(
                                        id,
                                        Some(event(
                                            "Mihomo",
                                            "warning",
                                            "local log stream unavailable, retrying",
                                        )),
                                    );
                                }
                                waiting = true;
                            } else {
                                waiting = false;
                            }
                        } else if !waiting {
                            record(id, Some(event("Mihomo", "info", "waiting for core")));
                            waiting = true;
                        }
                        thread::sleep(Duration::from_millis(750));
                    }
                });
            }
            "stop" => {
                if let Some(s) = lock.as_mut().filter(|s| s.active) {
                    s.active = false;
                    s.push(event("Pixiu", "info", "capture stopped"));
                }
            }
            "clear" => *lock = None,
            "read" => {}
            _ => bail!("无效的调试操作"),
        }
        let Some(s) = lock.as_ref() else {
            drop(lock);
            let raw = if self.dir.join("mihomo.log").is_file() {
                self.logs()?
            } else {
                String::new()
            };
            return Ok(json!({"debug":"off","output":raw}));
        };
        let state = if s.active { "active" } else { "stopped" };
        let mut output = String::with_capacity(s.bytes + s.events.len());
        if s.dropped > 0 {
            output.push_str(&format!(
                "warning [Pixiu] buffer full, {} older events omitted\n",
                s.dropped
            ));
        }
        for row in &s.events {
            output.push_str(row);
            output.push('\n');
        }
        drop(lock);
        Ok(json!({"debug":state,"output":scrub(&output)}))
    }
}

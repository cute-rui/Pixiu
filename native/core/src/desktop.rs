//! Desktop and CLI use the installed upstream programs, never a shell.
use super::*;
mod bootstrap;
mod capture;
use crate::local_rules::Groups;
use anyhow::anyhow;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};
use tempfile::NamedTempFile;

#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Config {
    pub remote: String,
    pub mihomo_binary: String,
    pub external_controller: String,
    pub wifi_blacklist: Vec<String>,
    pub interface: String,
    pub netbird_binary: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            remote: String::new(),
            mihomo_binary: "mihomo".into(),
            external_controller: "127.0.0.1:9090".into(),
            wifi_blacklist: vec![],
            interface: "wt0".into(),
            netbird_binary: "netbird".into(),
        }
    }
}

// Explicit paths in pixiu.toml win. For stock names prefer our verified release
// companions, resolving symlinks through the running application, never cwd.
pub fn executable(name: &str) -> PathBuf {
    if matches!(name, "netbird" | "mihomo") {
        if let Ok(path) = std::env::current_exe() {
            let adjacent = path.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if adjacent.is_file() {
                return adjacent;
            }
        }
    }
    PathBuf::from(name)
}

pub fn save(path: &Path, data: &str) -> Result<()> {
    let dir = path.parent().context("无效路径")?;
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(data.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

pub fn read(path: &Path, default: &str) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(default.to_owned()),
        Err(e) => Err(e.into()),
    }
}

pub struct Desktop {
    pub dir: PathBuf,
    pub config: PathBuf,
    pub settings: Config,
}

fn http() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .redirects(0)
        .build()
}
pub fn check_release() -> Result<Option<release::Update>> {
    let mut raw = String::new();
    http()
        .get(release::FEED)
        .set("User-Agent", &format!("Pixiu/{}", release::VERSION))
        .call()
        .map_err(|_| anyhow!("无法连接 GitHub，请稍后重试"))?
        .into_reader()
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut raw)?;
    release::check(&raw)
}

pub fn fetch(url: &str) -> Result<String> {
    let parsed = Url::parse(url).map_err(|_| anyhow!("订阅地址无效"))?;
    ensure!(
        matches!(parsed.scheme(), "https" | "http"),
        "仅支持 HTTP(S)"
    );
    let mut raw = String::new();
    http()
        .get(url)
        .call()
        .map_err(|_| anyhow!("下载失败，请检查订阅地址或网络"))?
        .into_reader()
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut raw)?;
    Profile::parse(&raw)?.yaml()
}

pub fn wifi() -> Option<String> {
    let run = |name: &str, args: &[&str]| {
        let out = Command::new(name).args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    if cfg!(windows) {
        run("netsh", &["wlan", "show", "interfaces"])?
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim() == "SSID")
            .map(|(_, v)| v.trim().to_owned())
    } else if cfg!(target_os = "macos") {
        run("networksetup", &["-getairportnetwork", "en0"])?
            .split_once(": ")
            .map(|(_, s)| s.to_owned())
    } else {
        run(
            "nmcli",
            &["-t", "-e", "no", "-f", "ACTIVE,SSID", "dev", "wifi"],
        )
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("yes:").map(String::from))
        })
        .or_else(|| run("iwgetid", &["-r"]))
    }
}

pub fn allowed(ssid: Option<&str>, blacklist: &[String], yes: bool) -> bool {
    yes || !ssid.is_some_and(|s| !s.is_empty() && blacklist.iter().any(|x| x == s))
}

impl Desktop {
    pub fn open() -> Result<Self> {
        let base = dirs::config_dir().context("无配置目录")?;
        let config = base.join("pixiu.toml");
        let mut settings: Config =
            toml::from_str(&read(&config, "")?).map_err(|_| anyhow!("pixiu.toml 格式错误"))?;
        let defaults = Config::default();
        if settings.mihomo_binary.is_empty() {
            settings.mihomo_binary = defaults.mihomo_binary;
        }
        if settings.external_controller.is_empty() {
            settings.external_controller = defaults.external_controller;
        }
        if settings.netbird_binary.is_empty() {
            settings.netbird_binary = defaults.netbird_binary;
        }
        Ok(Self {
            dir: base.join("pixiu-native"),
            config,
            settings,
        })
    }
    pub fn save_wifi(&self, lines: &str) -> Result<()> {
        let _lock = self.lock()?;
        let mut config: toml::Table =
            toml::from_str(&read(&self.config, "")?).map_err(|_| anyhow!("pixiu.toml 格式错误"))?;
        let names = lines
            .lines()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| toml::Value::String(v.to_owned()))
            .collect();
        config.insert("wifi_blacklist".into(), toml::Value::Array(names));
        save(&self.config, &toml::to_string_pretty(&config)?)
    }
    pub fn profile_path(&self) -> PathBuf {
        self.dir.join("profile.yaml")
    }
    pub fn profile(&self) -> Result<Profile> {
        Profile::parse(&read(&self.profile_path(), DEFAULT)?)
    }
    fn snapshot_path(&self, name: &str) -> Result<PathBuf> {
        ensure!(
            !name.is_empty()
                && name.len() <= 96
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-')),
            "配置名仅支持文字、数字、下划线与短横线"
        );
        Ok(self
            .dir
            .join("profiles")
            .join(format!("profile-{name}.yaml")))
    }
    pub fn snapshots(&self) -> Result<Vec<String>> {
        let folder = self.dir.join("profiles");
        if !folder.exists() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                if let Some(name) = entry
                    .file_name()
                    .to_str()
                    .and_then(|s| s.strip_prefix("profile-"))
                    .and_then(|s| s.strip_suffix(".yaml"))
                {
                    names.push(name.to_owned());
                }
            }
        }
        names.sort();
        Ok(names)
    }
    pub fn snapshot(&self, name: &str) -> Result<()> {
        let _lock = self.lock()?;
        let path = self.snapshot_path(name)?;
        ensure!(!path.exists(), "同名配置已存在");
        save(&path, &self.profile()?.yaml()?)
    }
    pub fn restore(&self, name: &str) -> Result<Profile> {
        let path = self.snapshot_path(name)?;
        ensure!(fs::symlink_metadata(&path)?.is_file(), "配置文件无效");
        let saved = Profile::parse(&fs::read_to_string(path)?)?;
        self.apply(&saved)?;
        Ok(saved)
    }
    pub fn init(&self) -> Result<()> {
        if !self.config.exists() {
            save(&self.config, &toml::to_string_pretty(&self.settings)?)?;
        }
        if !self.profile_path().exists() {
            save(&self.profile_path(), DEFAULT)?;
        }
        Ok(())
    }
    pub fn login(&self, server: &str, key: &str) -> Result<()> {
        let url = Url::parse(server)?;
        ensure!(
            matches!(url.scheme(), "https" | "http")
                && url.host().is_some()
                && url.password().is_none(),
            "服务器地址无效"
        );
        let mut args = vec!["login", "--management-url", server];
        let mut secret;
        if !key.is_empty() {
            secret = NamedTempFile::new()?;
            secret.write_all(key.as_bytes())?;
            secret.flush()?;
            args.extend([
                "--setup-key-file",
                secret.path().to_str().context("临时文件路径无效")?,
            ]);
        }
        self.netbird(&args)
            .map_err(|_| anyhow!("登录未完成，请检查服务、地址和账户凭据"))?;
        Ok(())
    }
    pub fn netbird(&self, args: &[&str]) -> Result<String> {
        let mut command = Command::new(executable(&self.settings.netbird_binary));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let out = command
            .args(args)
            .stdin(Stdio::null())
            .output()
            .context("请安装 NetBird 并检查服务")?;
        ensure!(
            out.status.success(),
            "NetBird {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8(out.stdout)?.trim().to_owned())
    }
    pub fn nb_status(&self) -> Result<Json> {
        // The stock CLI waits ten seconds for an absent daemon. Keep first
        // launch and standalone proxy operations responsive. Custom binaries
        // and daemon addresses still use upstream discovery.
        #[cfg(unix)]
        if self.settings.netbird_binary == "netbird"
            && std::env::var_os("NB_DAEMON_ADDR").is_none()
            && std::env::var_os("NETBIRD_DAEMON_ADDR").is_none()
            && !Path::new("/var/run/netbird.sock").exists()
            && !fs::read_dir("/var/run/netbird")
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "sock"))
        {
            bail!("NetBird 服务未启动");
        }
        Ok(serde_json::from_str(&self.netbird(&["status", "--json"])?)?)
    }
    pub fn nb_config(&self) -> Json {
        self.netbird(&["debug", "config"])
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }
    pub fn management_address(&self, config: &Json) -> Result<String> {
        if let Some(url) = config["managementUrl"].as_str().filter(|s| !s.is_empty()) {
            return Ok(url.to_owned());
        }
        // Older NetBird versions only report the URL in status.
        let status = self.nb_status().unwrap_or_default();
        status["management"]["url"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .context("无法读取管理服务器，请检查 NetBird 服务")
    }
    pub fn discover(&self) -> Result<String> {
        self.discover_urls()?
            .into_iter()
            .next()
            .context("没有可用的 SRV 记录")
    }
    pub fn discover_urls(&self) -> Result<Vec<String>> {
        let management = Url::parse(&self.management_address(&self.nb_config())?)?;
        let host = management
            .domain()
            .context("管理服务器需要域名")?
            .trim_end_matches('.')
            .to_string();
        std::thread::spawn(move || -> Result<Vec<String>> {
            let resolver = hickory_resolver::Resolver::from_system_conf()?;
            let records = resolver
                .srv_lookup(format!("_pixiu._tcp.{host}."))
                .map_err(|e| match e.kind() {
                    hickory_resolver::error::ResolveErrorKind::NoRecordsFound { .. } => {
                        anyhow!("当前管理域名没有发布订阅")
                    }
                    _ => anyhow!("订阅查询失败，请检查 DNS 或网络后重试"),
                })?;
            let mut list = records.iter().collect::<Vec<_>>();
            list.sort_by_key(|r| {
                (
                    r.priority(),
                    std::cmp::Reverse(r.weight()),
                    r.target().to_string(),
                    r.port(),
                )
            });
            let mut urls = Vec::new();
            for record in list {
                let domain = record.target().to_utf8();
                let target = domain.trim_end_matches('.');
                if record.port() == 0
                    || target.is_empty()
                    || target.parse::<IpAddr>().is_ok()
                    || !target.split('.').all(|label| {
                        !label.is_empty()
                            && !label.starts_with('-')
                            && !label.ends_with('-')
                            && label
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    })
                {
                    continue;
                }
                let Ok(addresses) = resolver.lookup_ip(domain.as_str()) else {
                    continue;
                };
                if addresses.iter().next().is_none()
                    || addresses.iter().any(|ip| {
                        ip.is_loopback()
                            || ip.is_unspecified()
                            || ip.is_multicast()
                            || match ip {
                                IpAddr::V4(x) => x.is_link_local(),
                                IpAddr::V6(x) => x.is_unicast_link_local(),
                            }
                    })
                {
                    continue;
                }
                let mut url = Url::parse("https://example.invalid/pixiu.yaml")?;
                if url.set_host(Some(target)).is_err() || url.domain().is_none() {
                    continue;
                }
                url.set_port(Some(record.port()))
                    .map_err(|_| anyhow!("SRV 端口无效"))?;
                let candidate = url.to_string();
                if !urls.contains(&candidate) {
                    urls.push(candidate);
                }
            }
            ensure!(!urls.is_empty(), "没有可用的 SRV 记录");
            Ok(urls)
        })
        .join()
        .map_err(|_| anyhow!("SRV 查询失败"))?
    }
    pub fn refresh(&self) -> Result<()> {
        if !self.settings.remote.is_empty() {
            save(&self.profile_path(), &fetch(&self.settings.remote)?)?;
        }
        Ok(())
    }
    fn secret(&self) -> Result<String> {
        let path = self.dir.join("controller.key");
        let mut key = read(&path, "")?;
        if key.is_empty() {
            let mut bytes = [0u8; 32];
            getrandom::fill(&mut bytes).map_err(|_| anyhow!("无法生成控制器密钥"))?;
            key = STANDARD.encode(bytes);
            save(&path, &key)?;
        }
        Ok(key)
    }
    fn lock(&self) -> Result<fs::File> {
        fs::create_dir_all(&self.dir)?;
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.dir.join("lock"))?;
        fs2::FileExt::try_lock_exclusive(&f).context("另一项 Pixiu 操作正在进行")?;
        Ok(f)
    }
    pub fn apply(&self, p: &Profile) -> Result<()> {
        let _lock = self.lock()?;
        self.write_runtime(p, self.process()?.is_some())
    }
    pub fn local_rules(&self) -> Result<Groups> {
        Groups::parse(&read(&self.dir.join("local-rules.json"), "[]")?)
    }

    // All groups are one atomic document shared with the CLI. Keep the
    // original subscription and snapshots untouched, even on a live reload.
    pub fn edit_local_rules(&self, edit: impl FnOnce(&mut Groups) -> Result<()>) -> Result<Groups> {
        let _lock = self.lock()?;
        let before = self.local_rules()?;
        let mut next = before.clone();
        edit(&mut next)?;
        let raw = next.json()?;
        Groups::parse(&raw)?;
        if next != before {
            let p = self.profile()?;
            let live = self.process()?.is_some();
            let path = self.dir.join("local-rules.json");
            save(&path, &raw)?;
            if let Err(err) = self.write_config(&p, live, &next) {
                save(&path, &before.json()?)?;
                return Err(err);
            }
        }
        Ok(next)
    }

    fn write_runtime(&self, p: &Profile, live: bool) -> Result<()> {
        self.write_config(p, live, &self.local_rules()?)?;
        save(&self.profile_path(), &p.yaml()?)
    }

    fn write_config(&self, p: &Profile, live: bool, groups: &Groups) -> Result<()> {
        let status = self.nb_status().unwrap_or_else(|_| {
            eprintln!("netbird daemon is not running");
            Json::Null
        });
        let runtime = p.runtime_with_groups(
            groups,
            &status,
            &self.settings.interface,
            &self.settings.external_controller,
            &self.secret()?,
        )?;
        let path = self.dir.join("config.yaml");
        let yaml = runtime.yaml()?;
        if live {
            self.prepare_geo(p, &yaml)?;
        }
        let old = if live { Some(read(&path, "")?) } else { None };
        save(&path, &yaml)?;
        if let Some(old) = old {
            if let Err(err) = self.api("PUT", "/configs?force=true", Some(json!({"payload":yaml})))
            {
                save(&path, &old)?;
                return Err(err);
            }
        }
        Ok(())
    }
    pub fn status(&self) -> Result<String> {
        Ok(match self.process()? {
            Some((_, pid)) => format!("running {pid}"),
            None => "stopped".into(),
        })
    }
    pub fn resources(&self) -> Result<resources::Usage> {
        let pid = self.process()?.map(|(_, pid)| pid.as_u32());
        let mut monitor = resources::desktop::Monitor::default();
        monitor.read(pid);
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL + Duration::from_millis(100));
        Ok(monitor.read(pid))
    }
    fn process(&self) -> Result<Option<(System, Pid)>> {
        let record = read(&self.dir.join("process.json"), "")?;
        if record.is_empty() {
            return Ok(None);
        }
        let (id, start, exe): (u32, u64, PathBuf) = serde_json::from_str(&record)?;
        let pid = Pid::from_u32(id);
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::Always)
                .with_cmd(UpdateKind::Always),
        );
        if let Some(p) = sys.process(pid) {
            if matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead) {
                return Ok(None);
            }
            ensure!(
                start == p.start_time()
                    && p.exe() == Some(exe.as_path())
                    && p.cmd().iter().any(|s| s == self.dir.as_os_str()),
                "进程标识不匹配，拒绝操作"
            );
            return Ok(Some((sys, pid)));
        }
        Ok(None)
    }
    pub fn check_wifi(&self, yes: bool) -> Result<()> {
        if !self.settings.wifi_blacklist.is_empty() {
            ensure!(
                allowed(wifi().as_deref(), &self.settings.wifi_blacklist, yes),
                "当前 Wi-Fi 在黑名单中，请确认后使用 --yes"
            );
        }
        Ok(())
    }
    pub fn start(&self, yes: bool) -> Result<String> {
        self.check_wifi(yes)?;
        let _lock = self.lock()?;
        ensure!(self.process()?.is_none(), "Mihomo 已运行");
        if !self.settings.remote.is_empty()
            && (!self.profile_path().exists() || self.profile()?.0 == Profile::parse(DEFAULT)?.0)
        {
            self.refresh()?;
        }
        let profile = self.profile()?;
        self.prepare_geo(&profile, &profile.yaml()?)?;
        self.write_runtime(&profile, false)?;
        let log_path = self.dir.join("mihomo.log");
        if !log_path.exists() {
            save(&log_path, "")?;
        }
        let log = fs::OpenOptions::new().append(true).open(log_path)?;
        let mut command = Command::new(executable(&self.settings.mihomo_binary));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .arg("-d")
            .arg(&self.dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .context("无法启动 Mihomo")?;
        let id = child.id();
        let pid = Pid::from_u32(id);
        let ready = (|| -> Result<()> {
            let mut sys = System::new();
            for _ in 0..60 {
                ensure!(child.try_wait()?.is_none(), "Mihomo 启动失败，请查看日志");
                sys.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing()
                        .with_exe(UpdateKind::Always)
                        .with_cmd(UpdateKind::Always),
                );
                if let Some(p) = sys.process(pid) {
                    if let Some(exe) = p.exe() {
                        if p.cmd().iter().any(|s| s == self.dir.as_os_str())
                            && self.api("GET", "/version", None).is_ok()
                        {
                            save(
                                &self.dir.join("process.json"),
                                &serde_json::to_string(&(id, p.start_time(), exe))?,
                            )?;
                            return Ok(());
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            bail!("Mihomo 控制器未就绪")
        })();
        if let Err(err) = ready {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        self.status()
    }
    pub fn stop(&self) -> Result<()> {
        let _lock = self.lock()?;
        if let Some((sys, pid)) = self.process()? {
            let p = sys.process(pid).unwrap();
            ensure!(
                p.kill_with(sysinfo::Signal::Term)
                    .unwrap_or_else(|| p.kill()),
                "停止失败"
            );
            // During teardown Linux may drop /proc/pid/{cmdline,exe} before
            // the process becomes a zombie. Poll liveness only after the
            // one verified signal. Never send another signal to a reused PID.
            let mut watcher = System::new();
            for attempt in 0..=100 {
                watcher.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing(),
                );
                if watcher.process(pid).is_none_or(|current| {
                    current.start_time() != p.start_time()
                        || matches!(
                            current.status(),
                            ProcessStatus::Zombie | ProcessStatus::Dead
                        )
                }) {
                    break;
                }
                ensure!(attempt < 100, "进程未退出");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let path = self.dir.join("process.json");
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
    fn controller(&self, method: &str, path: &str, body: Option<Json>) -> Result<ureq::Response> {
        let addr: SocketAddr = self.settings.external_controller.parse()?;
        ensure!(addr.ip().is_loopback(), "只支持本地控制器");
        let request = http()
            .request(method, &format!("http://{addr}{path}"))
            .set("Authorization", &format!("Bearer {}", self.secret()?));
        let res = match body {
            Some(v) => request.send_json(v),
            None => request.call(),
        }
        .map_err(|_| anyhow!("Mihomo 控制请求失败，请检查运行状态及日志"))?;
        ensure!((200..300).contains(&res.status()), "控制器拒绝请求");
        Ok(res)
    }
    // /connections always includes metadata. Count entries without building a
    // JSON object for each connection until the user opens the list.
    pub fn traffic(&self) -> Result<Json> {
        let raw = self
            .controller("GET", "/connections", None)?
            .into_string()?;
        traffic_totals(&raw)
    }
    pub fn api(&self, method: &str, path: &str, body: Option<Json>) -> Result<Json> {
        let raw = self.controller(method, path, body)?.into_string()?;
        Ok(if raw.trim().is_empty() {
            Json::Null
        } else {
            serde_json::from_str(&raw)?
        })
    }
    pub fn inspect(&self, section: &str) -> Result<Json> {
        let path = match section {
            "version" => "/version",
            "rules" => "/rules",
            "groups" => "/proxies",
            "rule-providers" => "/providers/rules",
            "proxy-providers" => "/providers/proxies",
            _ => bail!("未知的查询项"),
        };
        self.api("GET", path, None)
    }
    fn group_path(group: &str) -> Result<String> {
        ensure!(!matches!(group, "." | ".." | ""), "代理组名称无效");
        let encoded = url::form_urlencoded::byte_serialize(group.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        Ok(format!("/proxies/{encoded}"))
    }
    pub fn group(&self, group: &str) -> Result<Json> {
        self.api("GET", &Self::group_path(group)?, None)
    }
    pub fn select(&self, group: &str, node: &str) -> Result<()> {
        self.api("PUT", &Self::group_path(group)?, Some(json!({"name":node})))?;
        Ok(())
    }
    pub fn close_connection(&self, id: &str) -> Result<()> {
        ensure!(
            !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
            "连接 ID 无效"
        );
        self.api("DELETE", &format!("/connections/{id}"), None)?;
        Ok(())
    }
    pub fn logs(&self) -> Result<String> {
        let mut f = fs::File::open(self.dir.join("mihomo.log"))?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(128 * 1024)))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        Ok(String::from_utf8_lossy(&buf).to_string())
    }
}

#[test]
fn wifi_guard() {
    let list = ["guest".into()];
    assert!(!allowed(Some("guest"), &list, false));
    assert!(allowed(Some("guest"), &list, true));
    assert!(allowed(None, &list, false));
    assert!(allowed(Some(""), &list, false));
    assert!(allowed(Some("guest"), &[], false));
    assert!(allowed(Some("other"), &list, false));
}

#[test]
fn snapshots_are_named_and_never_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let d = Desktop {
        dir: tmp.path().into(),
        config: tmp.path().join("settings"),
        settings: Config::default(),
    };
    assert!(d.snapshots().unwrap().is_empty());
    assert!(d.snapshot("../outside").is_err());
    assert!(d.snapshot("").is_err());
    d.snapshot("公司-1").unwrap();
    assert!(d.snapshot("公司-1").is_err());
    assert_eq!(d.snapshots().unwrap(), ["公司-1"]);
}

fn traffic_totals(raw: &str) -> Result<Json> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Snapshot {
        upload_total: u64,
        download_total: u64,
        connections: Option<Vec<serde::de::IgnoredAny>>,
    }
    let snap: Snapshot = serde_json::from_str(raw)?;
    Ok(
        json!({"uploadTotal":snap.upload_total,"downloadTotal":snap.download_total,
        "count":snap.connections.as_ref().map_or(0,Vec::len)}),
    )
}

#[test]
fn dashboard_keeps_only_counters() {
    for (connections, count) in [
        (Json::Null, 0),
        (json!([]), 0),
        (json!([{"id":"a"},{"metadata":{"host":"b"}}]), 2),
    ] {
        let raw = json!({"uploadTotal":5,"downloadTotal":8,"connections":connections});
        assert_eq!(
            traffic_totals(&raw.to_string()).unwrap(),
            json!({"uploadTotal":5,"downloadTotal":8,"count":count})
        );
    }
}

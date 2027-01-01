//! Isolate first-run downloads and single-node probes from the live selector.
//! The bundled core accepts configuration on stdin. No profile, listener,
//! controller or credentials from the user's running service are changed.
use super::*;
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

struct Probe {
    child: std::process::Child,
    _dir: tempfile::TempDir,
    proxy: ureq::Proxy,
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn standalone(node: &Value) -> bool {
    node["server"].as_str().is_some_and(|s| !s.is_empty())
        && node["type"].as_str() != Some("direct")
        && node["dialer-proxy"].as_str().is_none_or(str::is_empty)
}

impl Probe {
    fn new(desktop: &Desktop, node: &Value) -> Result<Self> {
        ensure!(standalone(node), "请选择独立代理节点");
        let mut node = node.clone();
        node["name"] = Value::from("Target");
        let dir = tempfile::tempdir()?;
        let socket = TcpListener::bind("127.0.0.1:0")?;
        let addr = socket.local_addr()?;
        let mut token = [0u8; 16];
        getrandom::fill(&mut token).map_err(|_| anyhow!("无法创建测试会话"))?;
        let key = u128::from_le_bytes(token);
        let proxy = ureq::Proxy::new(format!("http://pixiu:{key}@{addr}"))?;
        let config = json!({
            "port":addr.port(), "allow-lan":false, "authentication":[format!("pixiu:{key}")],
            "proxies":[node], "rules":["MATCH,Target"], "log-level":"silent"
        });
        let mut cmd = Command::new(executable(&desktop.settings.mihomo_binary));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        drop(socket);
        let child = cmd
            .arg("-d")
            .arg(dir.path())
            .args(["-f", "-"])
            .env_remove("CLASH_CONFIG_STRING")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("无法启动节点测试，请检查 Mihomo")?;
        let mut probe = Self {
            child,
            _dir: dir,
            proxy,
        };
        serde_json::to_writer(
            probe.child.stdin.take().context("无法配置测试节点")?,
            &config,
        )?;
        for _ in 0..80 {
            ensure!(probe.child.try_wait()?.is_none(), "节点配置无效");
            if TcpStream::connect_timeout(&addr, Duration::from_millis(60)).is_ok() {
                return Ok(probe);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        bail!("节点测试启动超时")
    }
}

fn agent(probe: Option<&Probe>, seconds: u64, redirects: u32) -> ureq::Agent {
    let builder = ureq::AgentBuilder::new()
        .https_only(true)
        .timeout_connect(Duration::from_secs(7))
        .timeout(Duration::from_secs(seconds))
        .redirects(redirects);
    match probe {
        Some(p) => builder.proxy(p.proxy.clone()).build(),
        None => builder.build(),
    }
}

struct Database {
    path: PathBuf,
    url: String,
    dat: bool,
    required: bool,
}

// Scan the top-level protobuf record lengths so even a truncated tail after
// the CN entry cannot be committed as a complete database.
fn valid_list(file: fs::File, mut remaining: u64) -> Result<bool> {
    let mut reader = std::io::BufReader::new(file);
    let mut cn = false;
    let mut tag = [0u8];
    while remaining != 0 {
        reader.read_exact(&mut tag)?;
        if tag[0] != 10 {
            return Ok(false);
        }
        remaining -= 1;
        let mut size = 0u64;
        for shift in [0, 7, 14, 21] {
            reader.read_exact(&mut tag)?;
            remaining -= 1;
            size |= u64::from(tag[0] & 127) << shift;
            if tag[0] < 128 {
                break;
            }
        }
        if tag[0] >= 128 || size < 4 || size > remaining {
            return Ok(false);
        }
        let mut prefix = [0u8; 4];
        reader.read_exact(&mut prefix)?;
        if prefix[0] != 10 {
            return Ok(false);
        }
        cn |= prefix.eq_ignore_ascii_case(b"\x0a\x02CN");
        reader.seek_relative((size - 4) as i64)?;
        remaining -= size;
    }
    Ok(cn)
}

impl Database {
    fn valid(&self, path: &Path) -> bool {
        let Ok(mut f) = fs::File::open(path) else {
            return false;
        };
        let Ok(size) = f.metadata().map(|m| m.len()) else {
            return false;
        };
        if size < 6 || size > 128 << 20 {
            return false;
        }
        if self.dat {
            return valid_list(f, size).unwrap_or(false);
        }
        // MaxMind DB metadata is in the final 128 KiB.
        let mut tail = Vec::new();
        let marker = b"\xab\xcd\xefMaxMind.com";
        f.seek(SeekFrom::Start(size.saturating_sub(128 << 10)))
            .is_ok()
            && f.read_to_end(&mut tail).is_ok()
            && tail.windows(marker.len()).any(|s| s == marker)
    }

    fn download(&self, client: &ureq::Agent) -> Result<()> {
        let response = client
            .get(&self.url)
            .call()
            .map_err(|_| anyhow!("数据库下载失败"))?;
        ensure!(response.status() == 200, "数据库响应无效");
        let length = response
            .header("Content-Length")
            .and_then(|s| s.parse::<u64>().ok());
        let mut tmp = NamedTempFile::new_in(self.path.parent().context("无数据库目录")?)?;
        let size = std::io::copy(&mut response.into_reader().take((128 << 20) + 1), &mut tmp)?;
        ensure!(
            length.is_none_or(|n| n == size) && self.valid(tmp.path()),
            "数据库不完整"
        );
        tmp.persist(&self.path)?;
        Ok(())
    }
}

impl Desktop {
    pub fn test_node(&self, name: &str) -> Result<u128> {
        let p = self.profile()?;
        let node = p.0["proxies"]
            .as_sequence()
            .into_iter()
            .flatten()
            .find(|item| item["name"].as_str() == Some(name))
            .context("节点不存在")?;
        let probe = Probe::new(self, node)?;
        let client = agent(Some(&probe), 8, 0);
        for (url, status) in [
            ("https://www.gstatic.com/generate_204", 204),
            ("https://1.1.1.1/cdn-cgi/trace", 200),
        ] {
            let start = Instant::now();
            if client
                .get(url)
                .call()
                .is_ok_and(|response| response.status() == status)
            {
                return Ok(start.elapsed().as_millis().max(1));
            }
        }
        bail!("节点测试失败，请检查网络和节点设置")
    }

    fn missing_databases(&self, p: &Profile, yaml: &str) -> Vec<Database> {
        let names: Vec<_> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| f.file_name().into_string().ok())
            .collect();
        let file = |key: &str, aliases: &[&str], remote: &str, required: bool| {
            let name = names
                .iter()
                .find(|n| aliases.iter().any(|a| n.eq_ignore_ascii_case(a)))
                .map(String::as_str)
                .unwrap_or(aliases[0]);
            let url = p.0["geox-url"][key].as_str().map(str::to_owned).unwrap_or_else(|| {
                format!("https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/{remote}")
            });
            Database {
                path: self.dir.join(name),
                url,
                dat: remote.ends_with(".dat"),
                required,
            }
        };
        let geoip = yaml.contains("GEOIP")
            || p.0["dns"]["fallback"].as_sequence().is_some_and(|v| {
                !v.is_empty() && p.0["dns"]["fallback-filter"]["geoip"].as_bool() != Some(false)
            });
        let mut files = vec![
            if p.0["geodata-mode"].as_bool() == Some(true) {
                file("geoip", &["GeoIP.dat"], "geoip.dat", geoip)
            } else {
                file(
                    "mmdb",
                    &["geoip.metadb", "Country.mmdb", "geoip.db"],
                    "geoip.metadb",
                    geoip,
                )
            },
            file(
                "asn",
                &["ASN.mmdb"],
                "GeoLite2-ASN.mmdb",
                yaml.contains("IP-ASN"),
            ),
        ];
        if yaml.contains("GEOSITE") || yaml.contains("geosite:") {
            files.push(file("geosite", &["GeoSite.dat"], "geosite.dat", true));
        }
        files.retain(|db| !db.valid(&db.path));
        files
    }

    pub(super) fn prepare_geo(&self, p: &Profile, yaml: &str) -> Result<()> {
        let mut files = self.missing_databases(p, yaml);
        if files.is_empty() {
            return Ok(());
        }
        let start = Instant::now();
        for node in p.0["proxies"].as_sequence().into_iter().flatten() {
            if start.elapsed() > Duration::from_secs(45) {
                break;
            }
            if let Ok(probe) = Probe::new(self, node) {
                let client = agent(Some(&probe), 35, 3);
                files.retain(|db| db.download(&client).is_err());
                if files.is_empty() {
                    return Ok(());
                }
            }
        }
        let direct = agent(None, 35, 3);
        for db in files {
            if db.download(&direct).is_err() && db.required {
                bail!(
                    "无法下载或校验 {}，请检查节点和直连网络",
                    db.path.file_name().unwrap_or_default().to_string_lossy()
                );
            }
        }
        Ok(())
    }
}

#[test]
fn detects_incomplete_dat_even_after_cn() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("GeoIP.dat");
    let db = Database {
        path,
        url: String::new(),
        dat: true,
        required: true,
    };
    fs::write(&db.path, b"\x0a\x04\x0a\x02CN\x0a\x04\x0a\x02US").unwrap();
    assert!(db.valid(&db.path));
    fs::write(&db.path, b"\x0a\x04\x0a\x02CN\x0a\x04\x0a\x02U").unwrap();
    assert!(!db.valid(&db.path));
}

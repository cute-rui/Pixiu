//! Pixiu policy lives outside the two upstream cores. Only runtime copies are decorated.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value as Json, json};
use serde_yaml::Value;
use std::net::{IpAddr, SocketAddr};
use url::Url;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod desktop;
pub mod diagnostics;
pub mod local_rules;
pub mod release;
pub mod resources;

pub const DEFAULT: &str = r#"mixed-port: 7890
mode: rule
log-level: info
dns:
  enable: true
  enhanced-mode: redir-host
  nameserver: [1.1.1.1]
tun:
  enable: false
  auto-route: true
  auto-detect-interface: true
proxies: []
rules: ["MATCH,DIRECT"]
"#;

#[derive(Clone, Debug)]
pub struct Profile(pub Value);

fn as_yaml<T: serde::Serialize>(v: T) -> Value {
    serde_yaml::to_value(v).expect("plain configuration value")
}

fn overlay(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64,
        IpAddr::V6(ip) => ip.octets()[0] & 0xfe == 0xfc,
    }
}

fn push_unique(list: &mut Value, item: &str) -> Result<()> {
    if list.is_null() {
        *list = as_yaml(Vec::<String>::new());
    }
    let items = list.as_sequence_mut().context("需要列表")?;
    let val = Value::from(item);
    if !items.contains(&val) {
        items.push(val);
    }
    Ok(())
}

impl Profile {
    pub fn parse(raw: &str) -> Result<Self> {
        ensure!(raw.len() <= 8 * 1024 * 1024, "配置超过 8 MiB");
        let raw = raw.trim();
        let decoded;
        let body = if !raw.contains(':') {
            decoded =
                String::from_utf8(STANDARD.decode(raw.split_whitespace().collect::<String>())?)?;
            decoded.as_str()
        } else {
            raw
        };
        let mut v: Value =
            serde_yaml::from_str(body).map_err(|_| anyhow::anyhow!("YAML 格式错误"))?;
        ensure!(v.is_mapping(), "配置需要 YAML 对象");
        v.apply_merge()?;
        for key in [
            "dns",
            "tun",
            "sniffer",
            "hosts",
            "rule-providers",
            "proxy-providers",
        ] {
            ensure!(v[key].is_null() || v[key].is_mapping(), "{key} 需要对象");
        }
        for key in ["rules", "proxies", "proxy-groups"] {
            ensure!(v[key].is_null() || v[key].is_sequence(), "{key} 需要列表");
        }
        ensure!(
            ["rules", "proxies", "proxy-providers"]
                .iter()
                .any(|k| !v[*k].is_null()),
            "未找到规则或节点"
        );
        if let Some(nodes) = v["proxies"].as_sequence() {
            for n in nodes {
                ensure!(
                    n["name"].is_string() && n["type"].is_string(),
                    "节点缺少名称或类型"
                );
            }
        }
        // Bare subscriptions have no group that can be controlled via
        // /proxies. Give only those a selector. Never discard existing rules.
        if let Some(nodes) = v["proxies"].as_sequence().filter(|nodes| !nodes.is_empty()) {
            if v["proxy-groups"].as_sequence().is_none_or(Vec::is_empty) {
                let names = nodes
                    .iter()
                    .map(|n| n["name"].as_str().unwrap())
                    .collect::<Vec<_>>();
                let name = if names.contains(&"Pixiu") {
                    "Pixiu Select"
                } else {
                    "Pixiu"
                };
                ensure!(!names.contains(&name), "代理组名称冲突");
                let group = as_yaml(json!([{"type":"select","name":name,"proxies":names}]));
                v["proxy-groups"] = group;
                if v["rules"].as_sequence().is_none_or(Vec::is_empty) {
                    v["rules"] = as_yaml([format!("MATCH,{name}")]);
                }
            }
        }
        Ok(Self(v))
    }

    pub fn yaml(&self) -> Result<String> {
        Ok(serde_yaml::to_string(&self.0)?)
    }

    pub fn section(&self, key: &str) -> Result<String> {
        if self.0[key].is_null() {
            return Ok(String::new());
        }
        Ok(serde_yaml::to_string(&self.0[key])?)
    }

    pub fn change(&mut self, key: &str, yaml: &str) -> Result<()> {
        let value: Value =
            serde_yaml::from_str(yaml).map_err(|_| anyhow::anyhow!("YAML 格式错误"))?;
        match key {
            "dns" | "tun" | "sniffer" | "hosts" | "rule-providers" | "proxy-providers" => {
                ensure!(value.is_mapping(), "请输入 YAML 对象")
            }
            "proxy-groups" => ensure!(
                value.as_sequence().is_some_and(|s| s
                    .iter()
                    .all(|g| g["name"].is_string() && g["type"].is_string())),
                "需要带名称和类型的组列表"
            ),
            "rules" => ensure!(
                value
                    .as_sequence()
                    .is_some_and(|s| s.iter().all(Value::is_string)),
                "规则应为 YAML 字符串列表"
            ),
            "mode" => ensure!(matches!(yaml, "rule" | "direct" | "global"), "未知模式"),
            "log-level" => ensure!(
                matches!(yaml, "debug" | "info" | "warning" | "error" | "silent"),
                "未知日志等级"
            ),
            _ => bail!("不支持的配置项"),
        }
        self.0[key] = value;
        Ok(())
    }

    pub fn resolver(&mut self, value: &str) -> Result<()> {
        let entry = value.trim();
        if entry.parse::<IpAddr>().is_err() && entry.parse::<SocketAddr>().is_err() {
            let url = Url::parse(entry).context("需要 IP、DoH 或 DoT 地址")?;
            ensure!(
                matches!(url.scheme(), "https" | "tls" | "quic" | "tcp") && url.host().is_some(),
                "DNS 地址无效"
            );
        }
        if self.0["dns"].is_null() {
            self.0["dns"] = as_yaml(json!({}));
        }
        let dns = &mut self.0["dns"];
        dns["enable"] = Value::Bool(true);
        dns["nameserver"] = as_yaml([entry]);
        Ok(())
    }

    /// Add a narrow exception ahead of any catch-all. Keep providers and order intact.
    pub fn exception(&mut self, pattern: &str, route: &str) -> Result<()> {
        let pattern = pattern.trim().trim_end_matches('.');
        ensure!(
            !pattern.is_empty() && !pattern.contains([',', '\r', '\n', ' ']),
            "请输入域名或 CIDR"
        );
        let target = match route {
            "DIRECT" | "REJECT" => route,
            "proxy" => self.selector().context("请先添加代理节点")?,
            _ => bail!("策略无效"),
        };
        let matcher = if let Some((ip, mask)) = pattern.split_once('/') {
            let ip: IpAddr = ip.parse()?;
            let bits = mask.parse::<u8>()?;
            ensure!(
                bits > 0 && bits <= if ip.is_ipv4() { 32 } else { 128 },
                "请指定非默认网段"
            );
            format!("IP-CIDR,{ip}/{bits}")
        } else if let Ok(ip) = pattern.parse::<IpAddr>() {
            format!("IP-CIDR,{ip}/{}", if ip.is_ipv4() { 32 } else { 128 })
        } else {
            let domain = url::Host::parse(pattern)?.to_string();
            ensure!(
                !domain.contains([',', '/', '*', ':'])
                    && domain.split('.').all(|label| !label.is_empty()),
                "请输入域名"
            );
            format!("DOMAIN-SUFFIX,{domain}")
        };
        let prefix = format!("{matcher},");
        let rule = Value::from(format!("{prefix}{target}"));
        if self.0["rules"].is_null() {
            self.0["rules"] = as_yaml(Vec::<String>::new());
        }
        let rules = self.0["rules"].as_sequence_mut().context("规则不是列表")?;
        rules.retain(|s| !s.as_str().is_some_and(|rule| rule.starts_with(&prefix)));
        rules.insert(0, rule);
        Ok(())
    }

    pub fn nodes(&self) -> Json {
        Json::Array(self.0["proxies"].as_sequence().into_iter().flatten()
            .map(|n| json!({"name":n["name"],"type":n["type"],"server":n["server"],"port":n["port"],"ipv4Only":n["ip-version"].as_str() == Some("ipv4")})).collect())
    }

    pub fn selector(&self) -> Option<&str> {
        self.0["proxy-groups"]
            .as_sequence()?
            .iter()
            .find(|g| g["type"].as_str() == Some("select"))?["name"]
            .as_str()
    }

    pub fn add(
        &mut self,
        kind: &str,
        name: &str,
        address: &str,
        user: &str,
        password: &str,
    ) -> Result<()> {
        let name = name.trim();
        let kind = match kind {
            "s5" | "socks5" => "socks5",
            "http" | "ss" => kind,
            _ => bail!("仅支持 ss、socks5、http"),
        };
        ensure!(
            !name.is_empty()
                && !name.contains([',', '\n', '\r'])
                && !matches!(name, "DIRECT" | "REJECT" | "GLOBAL" | "Pixiu"),
            "节点名称无效"
        );
        let url = Url::parse(&format!("tcp://{address}"))?;
        ensure!(
            url.path().is_empty()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "请输入 主机:端口"
        );
        let server = url.host_str().context("需要主机")?.trim_matches(['[', ']']);
        let port = url.port().filter(|p| *p > 0).context("需要有效端口")?;
        let mut n = json!({"name":name,"type":kind,"server":server,"port":port});
        if kind == "ss" {
            ensure!(
                !user.is_empty() && !password.is_empty(),
                "SS 需要加密方式及密码"
            );
            n["cipher"] = user.into();
        } else if !user.is_empty() {
            n["username"] = user.into();
        }
        if !password.is_empty() {
            n["password"] = password.into();
        }
        if self.0["proxies"].is_null() {
            self.0["proxies"] = as_yaml(Vec::<String>::new());
        }
        let nodes = self.0["proxies"]
            .as_sequence_mut()
            .context("节点列表无效")?;
        ensure!(
            !nodes.iter().any(|p| p["name"].as_str() == Some(name)),
            "节点名重复"
        );
        nodes.push(as_yaml(n));
        let first = nodes.len() == 1;
        if self.selector().is_none() {
            if self.0["proxy-groups"].is_null() {
                self.0["proxy-groups"] = as_yaml(Vec::<String>::new());
            }
            let groups = self.0["proxy-groups"]
                .as_sequence_mut()
                .context("组列表无效")?;
            ensure!(
                !groups.iter().any(|g| g["name"].as_str() == Some("Pixiu")),
                "Pixiu 组重名"
            );
            groups.insert(
                0,
                as_yaml(json!({"name":"Pixiu","type":"select","proxies":[name]})),
            );
            if self.0["rules"].is_null() || self.0["rules"] == as_yaml(["MATCH,DIRECT"]) {
                self.0["rules"] = as_yaml(["MATCH,Pixiu"]);
            }
        } else {
            let group = self.0["proxy-groups"]
                .as_sequence_mut()
                .unwrap()
                .iter_mut()
                .find(|g| g["type"].as_str() == Some("select"))
                .unwrap();
            if group["name"].as_str() == Some("Pixiu")
                && group["proxies"] == as_yaml(["DIRECT"])
                && first
            {
                group["proxies"] = as_yaml([name]);
            } else {
                push_unique(&mut group["proxies"], name)?;
            }
        }
        Ok(())
    }

    /// Update an endpoint without losing optional transport fields, group order or rules.
    pub fn update_node(
        &mut self,
        name: &str,
        address: &str,
        user: &str,
        password: &str,
    ) -> Result<()> {
        let node = self.0["proxies"]
            .as_sequence_mut()
            .context("没有节点")?
            .iter_mut()
            .find(|n| n["name"].as_str() == Some(name))
            .context("找不到节点")?;
        let kind = node["type"].as_str().context("未知类型")?;
        let secret = if password.is_empty() {
            node["password"].as_str().unwrap_or("")
        } else {
            password
        };
        let mut checked = Self::parse(DEFAULT)?;
        checked.add(kind, name, address, user, secret)?;
        for key in ["server", "port", "username", "cipher", "password"] {
            let value = &checked.0["proxies"][0][key];
            if value.is_null() {
                node.as_mapping_mut().unwrap().remove(Value::from(key));
            } else {
                node[key] = value.clone();
            }
        }
        Ok(())
    }
    pub fn set_node_ipv4(&mut self, name: &str, enabled: bool) -> Result<()> {
        let node = self.0["proxies"]
            .as_sequence_mut()
            .context("没有节点")?
            .iter_mut()
            .find(|n| n["name"].as_str() == Some(name))
            .context("找不到节点")?;
        if enabled {
            let host = node["server"].as_str().context("缺少服务器地址")?;
            ensure!(
                !matches!(host.parse::<IpAddr>(), Ok(IpAddr::V6(_))),
                "仅 IPv4 节点需要 IPv4 地址或域名"
            );
            node["ip-version"] = "ipv4".into();
        } else if node["ip-version"].as_str() == Some("ipv4") {
            node.as_mapping_mut()
                .unwrap()
                .remove(Value::from("ip-version"));
        }
        Ok(())
    }

    pub fn drop_node(&mut self, name: &str) -> Result<()> {
        let mut edited = self.clone();
        let nodes = edited.0["proxies"].as_sequence_mut().context("没有节点")?;
        let idx = nodes
            .iter()
            .position(|n| n["name"].as_str() == Some(name))
            .context("找不到节点")?;
        nodes.remove(idx);
        let empty = nodes.is_empty();
        for rule in edited.0["rules"]
            .as_sequence()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            ensure!(
                rule.trim_end_matches(",no-resolve").rsplit(',').next() != Some(name),
                "请先修改指向该节点的分流规则"
            );
        }
        if let Some(groups) = edited.0["proxy-groups"].as_sequence_mut() {
            for group in groups {
                if let Some(entries) = group["proxies"].as_sequence_mut() {
                    entries.retain(|item| item.as_str() != Some(name));
                    if entries.is_empty() {
                        if empty {
                            entries.push(Value::from("DIRECT"));
                        } else {
                            bail!("请先为代理组添加其他节点");
                        }
                    }
                }
            }
        }
        *self = edited;
        Ok(())
    }
    pub fn toggle_tun(&mut self, enabled: bool) -> Result<()> {
        if self.0["tun"].is_null() {
            self.0["tun"] = as_yaml(json!({}));
        }
        let tun = &mut self.0["tun"];
        ensure!(tun.is_mapping(), "TUN 配置需要对象");
        tun["enable"] = enabled.into();
        for k in ["auto-route", "auto-detect-interface"] {
            if tun[k].is_null() {
                tun[k] = true.into();
            }
        }
        Ok(())
    }
    pub fn drop_rule(&mut self, index: usize) -> Result<()> {
        let rules = self.0["rules"].as_sequence_mut().context("没有规则")?;
        ensure!(index < rules.len(), "规则已移除");
        ensure!(rules.len() > 1, "请保留至少一条分流规则");
        rules.remove(index);
        Ok(())
    }
    pub fn runtime(
        &self,
        status: &Json,
        iface: &str,
        controller: &str,
        secret: &str,
    ) -> Result<Self> {
        self.runtime_with_groups(
            &local_rules::Groups::default(),
            status,
            iface,
            controller,
            secret,
        )
    }
    fn runtime_with_groups(
        &self,
        groups: &local_rules::Groups,
        status: &Json,
        iface: &str,
        controller: &str,
        secret: &str,
    ) -> Result<Self> {
        let mut profile = self.clone();
        groups.prepend(&mut profile)?;
        let mut doc = profile.0;
        let addr = controller
            .parse::<SocketAddr>()
            .context("控制器需要 IP:端口")?;
        ensure!(
            addr.ip().is_loopback() && addr.port() > 0,
            "只支持本地控制器"
        );
        for k in [
            "external-controller-tls",
            "external-controller-pipe",
            "external-controller-unix",
            "external-ui-url",
            "external-ui-name",
            "external-ui",
            "external-controller-cors",
        ] {
            doc.as_mapping_mut().unwrap().remove(Value::from(k));
        }
        doc["external-controller"] = Value::from(controller);
        doc["secret"] = Value::from(secret);
        if doc["tun"].is_null() {
            doc["tun"] = as_yaml(json!({}));
        }
        let excluded = &mut doc["tun"]["route-exclude-address"];
        for cidr in ["100.64.0.0/10", "fc00::/7"] {
            push_unique(excluded, cidr)?;
        }
        for network in status["networks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Json::as_str)
        {
            if let Some((ip, bits)) = network.split_once('/') {
                if let (Ok(ip), Ok(bits)) = (ip.parse::<IpAddr>(), bits.parse::<u8>()) {
                    if bits > 0 && bits <= if ip.is_ipv4() { 32 } else { 128 } {
                        push_unique(excluded, network)?;
                    }
                }
            }
        }
        let mut direct = Vec::new();
        for p in status["peers"]["details"].as_array().into_iter().flatten() {
            for s in [&p["iceCandidateEndpoint"]["remote"], &p["relayAddress"]]
                .into_iter()
                .filter_map(Json::as_str)
            {
                let ip = s
                    .parse::<IpAddr>()
                    .ok()
                    .or_else(|| s.parse::<SocketAddr>().ok().map(|a| a.ip()))
                    .or_else(|| {
                        Url::parse(s)
                            .ok()?
                            .host_str()?
                            .trim_matches(['[', ']'])
                            .parse()
                            .ok()
                    });
                if let Some(ip) = ip.filter(|ip| !overlay(*ip)) {
                    let cidr = format!("{ip}/{}", if ip.is_ipv4() { 32 } else { 128 });
                    push_unique(excluded, &cidr)?;
                    let rule = Value::from(format!("IP-CIDR,{cidr},DIRECT,no-resolve"));
                    if !direct.contains(&rule) {
                        direct.push(rule);
                    }
                }
            }
        }
        if let Some(rules) = doc["rules"].as_sequence_mut() {
            direct.retain(|r| !rules.contains(r));
            rules.splice(0..0, direct);
        }
        if let Some(nodes) = doc["proxies"].as_sequence_mut() {
            for n in nodes {
                if n["server"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .is_some_and(overlay)
                {
                    n["interface-name"] = Value::from(iface);
                }
            }
        }
        // NetBird installs split DNS in the operating system. Keep overlay
        // domains out of fake-IP and resolve them with the system resolver.
        if let Some(host) = status["fqdn"].as_str() {
            if let Some((_, suffix)) = host.trim_end_matches('.').split_once('.') {
                if suffix.contains('.') && doc["dns"]["enable"].as_bool() == Some(true) {
                    let domain = format!("+.{suffix}");
                    let dns = &mut doc["dns"];
                    if dns["nameserver-policy"].is_null() {
                        dns["nameserver-policy"] = as_yaml(json!({}));
                    }
                    ensure!(dns["nameserver-policy"].is_mapping(), "DNS 策略格式错误");
                    if dns["nameserver-policy"][&domain].is_null() {
                        dns["nameserver-policy"][&domain] = Value::from("system");
                    }
                    if dns["enhanced-mode"].as_str() == Some("fake-ip") {
                        push_unique(&mut dns["fake-ip-filter"], &domain)?;
                    }
                }
            }
        }
        Ok(Self(doc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ipv4_is_a_node_setting_not_a_global_profile_edit() {
        let mut profile = Profile::parse("ipv6: true\nproxies: [{name: A, type: http, server: localhost, port: 8080, ip-version: ipv6-prefer}, {name: B, type: socks5, server: 192.0.2.7, port: 1080}]").unwrap();
        profile.set_node_ipv4("A", false).unwrap();
        profile.set_node_ipv4("B", true).unwrap();
        assert_eq!(profile.nodes()[1]["ipv4Only"], true);
        assert_eq!(profile.0["ipv6"].as_bool(), Some(true));
        assert_eq!(
            profile.0["proxies"][0]["ip-version"].as_str(),
            Some("ipv6-prefer")
        );
        profile.set_node_ipv4("B", false).unwrap();
        assert!(profile.0["proxies"][1]["ip-version"].is_null());
    }

    #[test]
    fn overlay_dns_does_not_replace_subscription_policy() {
        let mut p = Profile::parse(DEFAULT).unwrap();
        p.change(
            "dns",
            "enable: true\nenhanced-mode: fake-ip\nnameserver-policy: {'+.work.test': 10.0.0.53}",
        )
        .unwrap();
        let status = json!({"fqdn":"device.mesh.example."});
        let r = p.runtime(&status, "wt0", "127.0.0.1:9090", "x").unwrap();
        assert_eq!(
            r.0["dns"]["nameserver-policy"]["+.mesh.example"].as_str(),
            Some("system")
        );
        assert_eq!(
            r.0["dns"]["nameserver-policy"]["+.work.test"].as_str(),
            Some("10.0.0.53")
        );
        assert_eq!(
            r.0["dns"]["fake-ip-filter"][0].as_str(),
            Some("+.mesh.example")
        );
    }
    #[test]
    fn raw_node_feeds_keep_rule_sets_and_get_a_selector() {
        let nodes = "proxies: [{name: edge, type: http, server: localhost, port: 3128}]";
        let bare = Profile::parse(nodes).unwrap();
        assert_eq!(bare.selector(), Some("Pixiu"));
        assert_eq!(bare.0["rules"][0].as_str(), Some("MATCH,Pixiu"));
        let mut doc = Profile::parse(&format!(
            "{nodes}\nrules: ['RULE-SET,work,DIRECT','MATCH,edge']"
        ))
        .unwrap();
        doc.change(
            "rule-providers",
            "work: {type: file, path: ./work.yaml, behavior: domain}",
        )
        .unwrap();
        doc.change("sniffer", "enable: true").unwrap();
        assert_eq!(doc.0["rules"][0].as_str(), Some("RULE-SET,work,DIRECT"));
        assert_eq!(
            doc.0["rule-providers"]["work"]["type"].as_str(),
            Some("file")
        );
        assert!(doc.change("proxy-groups", "[invalid]").is_err());
        assert_eq!(Profile::parse(&doc.yaml().unwrap()).unwrap().0, doc.0);
    }
    #[test]
    fn exceptions_and_resolver_keep_provider_rules() {
        let mut p = Profile::parse(
            "dns: {enhanced-mode: fake-ip}\nrules: ['RULE-SET,work,DIRECT','MATCH,REJECT']",
        )
        .unwrap();
        p.resolver("https://dns.example/dns-query").unwrap();
        p.exception("example.com", "REJECT").unwrap();
        p.exception("example.com", "DIRECT").unwrap();
        p.exception("2001:db8::/32", "REJECT").unwrap();
        assert!(p.exception("x,DIRECT", "REJECT").is_err());
        assert!(p.exception("::/0", "DIRECT").is_err());
        assert!(p.resolver("not a server").is_err());
        assert_eq!(p.0["dns"]["enhanced-mode"].as_str(), Some("fake-ip"));
        assert_eq!(
            p.0["rules"],
            as_yaml([
                "IP-CIDR,2001:db8::/32,REJECT",
                "DOMAIN-SUFFIX,example.com,DIRECT",
                "RULE-SET,work,DIRECT",
                "MATCH,REJECT"
            ])
        );
    }
    #[test]
    fn nodes_are_data_not_yaml() {
        let mut p = Profile::parse(DEFAULT).unwrap();
        for k in ["ss", "s5", "http"] {
            p.add(k, k, "[fd00::1]:1080", "aes-128-gcm", "x: #y\nline")
                .unwrap();
        }
        assert!(p.add("s5", "s5", "x:1", "", "").is_err());
        assert!(p.add("ss", "bad", "x:0", "x", "y").is_err());
        assert_eq!(p.0["rules"][0].as_str(), Some("MATCH,Pixiu"));
        assert!(!p.nodes().to_string().contains("line"));
        assert_eq!(Profile::parse(&p.yaml().unwrap()).unwrap().0, p.0);
    }
    #[test]
    fn runtime_only_and_idempotent() {
        let mut p = Profile::parse(DEFAULT).unwrap();
        p.0["external-ui-name"] = Value::from("dashboard");
        p.add("s5", "edge", "100.91.0.1:1080", "", "").unwrap();
        p.change(
            "dns",
            "enable: true\nnameserver-policy: {'+.mesh': 100.90.0.1}",
        )
        .unwrap();
        p.add("http", "public", "example.org:3128", "", "").unwrap();
        let status = json!({
            "networks":["10.0.0.0/8","0.0.0.0/0","::/0"],
            "peers":{"details":[
                {"iceCandidateEndpoint":{"remote":"1.2.3.4:80"},"relayAddress":"rels://[2001:db8::3]:443"},
                {"iceCandidateEndpoint":{"remote":"100.64.1.1:51820"},"relayAddress":"fd12::1"}
            ]}
        });
        let merge = |p: &Profile| {
            p.runtime(&status, "wt0", "127.0.0.1:9090", "token")
                .unwrap()
        };
        let r = merge(&p);
        assert!(r.0["external-ui-name"].is_null());
        assert_eq!(p.0["external-ui-name"].as_str(), Some("dashboard"));
        assert_eq!(merge(&r).0, r.0);
        assert_eq!(p.0["dns"], r.0["dns"]);
        assert!(p.0["secret"].is_null());
        assert_eq!(r.0["proxies"][0]["interface-name"].as_str(), Some("wt0"));
        assert!(r.0["proxies"][1]["interface-name"].is_null());
        assert_eq!(r.0["tun"]["enable"].as_bool(), Some(false));
        assert_eq!(
            r.0["tun"]["route-exclude-address"],
            as_yaml([
                "100.64.0.0/10",
                "fc00::/7",
                "10.0.0.0/8",
                "1.2.3.4/32",
                "2001:db8::3/128"
            ])
        );
        assert_eq!(
            r.0["rules"],
            as_yaml([
                "IP-CIDR,1.2.3.4/32,DIRECT,no-resolve",
                "IP-CIDR,2001:db8::3/128,DIRECT,no-resolve",
                "MATCH,Pixiu"
            ])
        );
        assert!(p.runtime(&status, "wt0", "0.0.0.0:9090", "").is_err());
        assert!(p.change("rules", "not-a-list").is_err());
    }
}

#[test]
fn edit_node_preserves_options_and_protects_rule_references() {
    let mut p=Profile::parse("proxies: [{type: http, name: edge, server: host, port: 8080, tls: true, password: saved}]\nrules: ['MATCH,edge']").unwrap();
    p.update_node("edge", "other:3128", "bob", "").unwrap();
    assert_eq!(p.0["proxies"][0]["tls"].as_bool(), Some(true));
    assert_eq!(p.0["proxies"][0]["password"].as_str(), Some("saved"));
    assert!(p.drop_node("edge").is_err());
    p.change("rules", "['MATCH,Pixiu']").unwrap();
    p.drop_node("edge").unwrap();
    assert_eq!(
        p.0["proxy-groups"][0]["proxies"][0].as_str(),
        Some("DIRECT")
    );
}

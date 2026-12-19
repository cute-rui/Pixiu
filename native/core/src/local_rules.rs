//! Per-device domain overrides. Never serialize them into a profile or snapshot.
use crate::{Profile, as_yaml};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Host;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Direct,
    Proxy,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub domains: Vec<String>,
    pub target: Target,
    pub exact: bool,
    pub enabled: bool,
}

impl Group {
    pub fn new(input: &str, target: Target, exact: bool, enabled: bool) -> Result<Self> {
        let mut seen = HashSet::new();
        let mut domains = Vec::new();
        for entry in input.split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | '、')) {
            if entry.is_empty() {
                continue;
            }
            let domain = normalize(entry).context("请只填写域名，去掉协议、端口、路径和通配符")?;
            if seen.insert(domain.clone()) {
                domains.push(domain);
            }
        }
        ensure!(!domains.is_empty(), "请先填写域名");
        Ok(Self {
            domains,
            target,
            exact,
            enabled,
        })
    }
}

fn normalize(entry: &str) -> Option<String> {
    if entry.contains('%') {
        return None;
    }
    let Host::Domain(host) = Host::parse(entry).ok()? else {
        return None;
    };
    let name = host.strip_suffix('.').unwrap_or(&host);
    if name.len() > 253
        || !name.contains('.')
        || !name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return None;
    }
    Some(name.to_owned())
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Groups(pub Vec<Group>);

impl Groups {
    pub fn parse(raw: &str) -> Result<Self> {
        let groups: Self = serde_json::from_str(raw).context("无法读取本机规则组")?;
        for g in &groups.0 {
            ensure!(
                !g.domains.is_empty() && g.domains.iter().all(|d| normalize(d).as_ref() == Some(d)),
                "本机规则组的域名无效"
            );
        }
        Ok(groups)
    }

    pub fn json(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn enabled(&self) -> usize {
        self.0.iter().filter(|g| g.enabled).count()
    }

    pub fn change(&mut self, index: usize, action: &str) -> Result<()> {
        ensure!(index < self.0.len(), "规则组已变更，请刷新");
        match action {
            "on" => self.0[index].enabled = true,
            "off" => self.0[index].enabled = false,
            "first" => {
                let group = self.0.remove(index);
                self.0.insert(0, group);
            }
            "remove" => {
                self.0.remove(index);
            }
            _ => anyhow::bail!("未知的规则组操作"),
        }
        Ok(())
    }

    // Run before the desktop runtime adds its NetBird exclusions.
    pub fn prepend(&self, profile: &mut Profile) -> Result<()> {
        if self.enabled() == 0 || matches!(profile.0["mode"].as_str(), Some("direct" | "global")) {
            return Ok(());
        }
        let mut head = Vec::new();
        for group in self.0.iter().filter(|g| g.enabled) {
            let target = match group.target {
                Target::Direct => "DIRECT",
                Target::Reject => "REJECT",
                Target::Proxy => {
                    let selector = profile
                        .selector()
                        .context("代理规则组需要可选出口，请添加节点或停用该组")?;
                    ensure!(
                        !selector.is_empty() && !selector.contains([',', '\n', '\r']),
                        "无法使用该代理组名称"
                    );
                    selector
                }
            };
            let kind = if group.exact {
                "DOMAIN"
            } else {
                "DOMAIN-SUFFIX"
            };
            for domain in &group.domains {
                head.push(serde_yaml::Value::String(format!(
                    "{kind},{domain},{target}"
                )));
            }
        }
        if let Some(rest) = profile.0["rules"].as_sequence_mut() {
            rest.splice(0..0, head);
        } else {
            profile.0["rules"] = as_yaml(head);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_and_deduplicate() {
        let g = Group::new(
            "Example.COM.\nexample.com，测试.example",
            Target::Direct,
            false,
            true,
        )
        .unwrap();
        assert_eq!(g.domains, ["example.com", "xn--0zwm56d.example"]);
        for input in [
            " ",
            "foo..com",
            "foo.com:80",
            "*.example.org",
            "a.com,DIRECT",
            "192.0.2.2",
            "[::1]",
            "https://a.com",
            "a.com/dir",
            "a.com\nMATCH,REJECT",
        ] {
            assert!(
                Group::new(input, Target::Proxy, false, true).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn local_order_and_selected_proxy_follow_the_active_subscription() {
        let mut groups = Groups(vec![
            Group::new("api.example.org", Target::Direct, true, true).unwrap(),
            Group::new("example.org b.example", Target::Proxy, false, true).unwrap(),
            Group::new("old.example", Target::Reject, true, false).unwrap(),
        ]);
        assert_eq!(Groups::parse(&groups.json().unwrap()).unwrap(), groups);
        for selector in ["First", "Second"] {
            let mut profile = Profile::parse(&format!(
                "proxy-groups: [{{type: select, name: {selector}}}]\nrules: ['MATCH,REJECT']"
            ))
            .unwrap();
            groups.prepend(&mut profile).unwrap();
            assert_eq!(
                profile.0["rules"],
                as_yaml([
                    "DOMAIN,api.example.org,DIRECT".to_string(),
                    format!("DOMAIN-SUFFIX,example.org,{selector}"),
                    format!("DOMAIN-SUFFIX,b.example,{selector}"),
                    "MATCH,REJECT".into()
                ])
            );
        }
        groups.change(1, "first").unwrap();
        groups.change(0, "off").unwrap();
        groups.change(1, "remove").unwrap();
        assert_eq!(groups.enabled(), 0);
        groups.change(1, "on").unwrap();
        let mut profile = Profile::parse(crate::DEFAULT).unwrap();
        groups.prepend(&mut profile).unwrap();
        assert_eq!(
            profile.0["rules"],
            as_yaml(["DOMAIN,old.example,REJECT", "MATCH,DIRECT"])
        );
    }
}

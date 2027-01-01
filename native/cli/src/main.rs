use anyhow::{Result, ensure};
use clap::{CommandFactory, Parser, Subcommand};
use pixiu_core::{
    Profile,
    desktop::*,
    local_rules::{Group, Target},
    release,
};
use std::{fs, io::Read, process::Command};

#[derive(Parser)]
#[command(version = release::VERSION, about = "Manage NetBird and Mihomo")]
struct Args {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    Init {
        #[arg(long)]
        yes: bool,
    },
    Update {
        #[arg(long)]
        all: bool,
        #[arg(long)]
        config: bool,
        #[arg(long)]
        core: bool,
        #[arg(long)]
        geodata: bool,
        #[arg(long)]
        ui: bool,
    },
    Apply,
    Start {
        #[arg(long)]
        yes: bool,
    },
    Status,
    /// Sample system CPU and RAM, plus the managed Mihomo process when running.
    Resources,
    Stop,
    Restart {
        #[arg(long)]
        yes: bool,
    },
    Log,
    /// Capture local diagnostics in memory and print a filtered report.
    Debug {
        #[arg(long,default_value_t=60,value_parser=clap::value_parser!(u64).range(1..=900))]
        seconds: u64,
    },
    Proxy {
        #[arg(value_parser=["export","unset"])]
        action: String,
    },
    Uninstall {
        #[arg(long)]
        yes: bool,
    },
    Completions {
        shell: clap_complete::Shell,
    },
    Cron {
        #[arg(value_parser=["enable","disable","status"])]
        action: String,
    },
    /// Check GitHub Releases and print the matching download without installing it.
    Upgrade {
        #[arg(long)]
        check: bool,
    },
    /// Forward all arguments and interactive stdio to the upstream NetBird CLI.
    #[command(alias = "nb", disable_help_flag = true)]
    Netbird {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Read a YAML profile from stdin.
    Import,
    Nodes,
    /// Measure HTTPS latency via a single proxy without changing the selection.
    TestNode {
        node: String,
    },
    /// List named local Mihomo profiles.
    Profiles,
    /// Save the current profile under a new name.
    Save {
        name: String,
    },
    /// Apply a previously saved profile, including to a running core.
    Restore {
        name: String,
    },
    Discover,
    Select {
        group: String,
        node: String,
    },
    /// Read a replacement YAML section from stdin, or print the current one.
    Section {
        #[arg(value_parser=["dns","rules","tun","mode","log-level","sniffer","hosts","rule-providers","proxy-providers","proxy-groups"])]
        key: String,
        #[arg(long)]
        set: bool,
    },
    Connections,
    /// Close one flow by its ID in connections.
    Close {
        id: String,
    },
    /// Clear the active resolver cache.
    FlushDns,
    /// Change the upstream resolver, preserving other DNS policies.
    Resolver {
        address: String,
    },
    /// Add or replace an ordered domain, IP or CIDR exception.
    Rule {
        pattern: String,
        #[arg(value_parser=["direct","proxy","reject"])]
        target: String,
    },
    /// Manage per-device groups in priority order. Indices start at 1.
    RuleGroup {
        #[command(subcommand)]
        command: GroupAction,
    },
    /// Inspect the running core's rules, groups or providers.
    Inspect {
        #[arg(value_parser=["rules","groups","rule-providers","proxy-providers","version"])]
        section: String,
    },
    /// Remove a proxy without dangling references in groups or rules.
    RemoveNode {
        name: String,
    },
    /// Enter the password through stdin, never argv.
    Add {
        #[arg(value_parser=["ss","s5","socks5","http"])]
        kind: String,
        name: String,
        address: String,
        #[arg(long, default_value = "")]
        user: String,
    },
}

#[derive(Subcommand)]
enum GroupAction {
    List,
    /// Add a group at the highest priority, or replace an existing group by number.
    Add {
        #[arg(value_parser=["direct","proxy","reject"])]
        target: String,
        #[arg(required = true)]
        domains: Vec<String>,
        #[arg(long)]
        exact: bool,
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        replace: Option<usize>,
    },
    /// Apply one change to multiple groups at once.
    Set {
        #[arg(value_parser=["on","off","first","remove"])]
        action: String,
        #[arg(required = true)]
        indices: Vec<usize>,
    },
}

fn stdin() -> Result<String> {
    let mut buf = String::new();
    std::io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut buf)?;
    ensure!(buf.len() <= 8 * 1024 * 1024, "input too large");
    Ok(buf)
}
fn main() -> Result<()> {
    let args = Args::parse();
    let d = Desktop::open()?;
    let settings = &d.settings;
    match args.command {
        Action::Init { yes } => {
            if yes {
                d.init()?;
            } else {
                println!("{} (use --yes)", d.config.display());
            }
        }
        Action::Update {
            all,
            config,
            core,
            geodata,
            ui,
        } => {
            if all || config || !(core || geodata || ui) {
                d.refresh()?;
                println!("profile: {}", d.profile_path().display());
            }
            if all || core {
                println!("mihomo: {}", settings.mihomo_binary);
            }
            if all || geodata || ui {
                println!(
                    "Mihomo manages geodata. Pixiu ships the native interface with each release."
                );
            }
        }
        Action::Apply => {
            if !settings.remote.is_empty() {
                d.refresh()?;
            }
            d.apply(&d.profile()?)?;
            println!("wrote {}", d.dir.join("config.yaml").display());
        }
        Action::Start { yes } => println!("{}", d.start(yes)?),
        Action::Status => println!("{}", d.status()?),
        Action::Resources => {
            use pixiu_core::resources::{mib, percent};
            let usage = d.resources()?;
            println!(
                "System CPU   {} ({} cores)",
                percent(usage.cpu),
                usage.cores
            );
            println!(
                "System RAM   {} ({})",
                usage.memory(),
                percent(usage.memory_percent())
            );
            if usage.process_bytes.is_some() {
                println!("Mihomo CPU   {}", percent(usage.process_cpu));
                println!("Mihomo RAM   {}", mib(usage.process_bytes));
            }
        }
        Action::Stop => d.stop()?,
        Action::Restart { yes } => {
            d.check_wifi(yes)?;
            d.stop()?;
            println!("{}", d.start(yes)?);
        }
        Action::Debug { seconds } => {
            d.debug_capture("start")?;
            eprintln!("Capturing for {seconds}s. Review domain names and IPs before sharing.");
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            let report = d.debug_capture("stop")?;
            println!("{}", report["output"].as_str().unwrap_or_default());
        }
        Action::Log => {
            if d.dir.join("mihomo.log").exists() {
                print!("{}", d.logs()?)
            } else {
                println!("no log yet")
            }
        }
        Action::Proxy { action } => {
            if action == "unset" {
                println!("unset http_proxy https_proxy all_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY")
            } else {
                let profile = d.profile()?;
                let port = profile.0["mixed-port"]
                    .as_u64()
                    .filter(|n| (1..=65535).contains(n))
                    .ok_or_else(|| anyhow::anyhow!("mixed-port is not enabled"))?;
                println!(
                    "export http_proxy=http://127.0.0.1:{port}\nexport https_proxy=http://127.0.0.1:{port}\nexport all_proxy=socks5://127.0.0.1:{port}"
                );
            }
        }
        Action::Uninstall { yes } => {
            if yes {
                d.stop()?;
                fs::remove_dir_all(&d.dir)?;
            } else {
                println!(
                    "would remove {} (use --yes), keeping shared pixiu.toml",
                    d.dir.display()
                )
            }
        }
        Action::Completions { shell } => {
            clap_complete::generate(shell, &mut Args::command(), "pixiu", &mut std::io::stdout())
        }
        Action::Cron { action } => {
            let path = d.dir.join("cron");
            if action == "enable" {
                save(&path, "17 * * * * pixiu update --all\n")?;
            }
            if action == "disable" && path.exists() {
                fs::remove_file(&path)?;
            }
            print!("{}", read(&path, "disabled\n")?);
        }
        Action::Upgrade { check } => {
            println!("pixiu {}", release::VERSION);
            if check {
                match check_release()? {
                    Some(update) => println!("Update available {}\n{}", update.version, update.url),
                    None => println!("No newer release available"),
                }
            } else {
                println!("{}", release::PAGE);
            }
        }
        Action::Netbird { args } => std::process::exit(
            Command::new(executable(&settings.netbird_binary))
                .args(args)
                .status()?
                .code()
                .unwrap_or(1),
        ),
        Action::Import => d.apply(&Profile::parse(&stdin()?)?)?,
        Action::Profiles => println!("{}", d.snapshots()?.join("\n")),
        Action::Save { name } => d.snapshot(&name)?,
        Action::Restore { name } => {
            d.restore(&name)?;
        }
        Action::Discover => println!("{}", d.discover()?),
        Action::Nodes => println!("{}", d.profile()?.nodes()),
        Action::TestNode { node } => println!("{} ms", d.test_node(&node)?),
        Action::Select { group, node } => d.select(&group, &node)?,
        Action::Section { key, set } => {
            let mut p = d.profile()?;
            if set {
                p.change(&key, stdin()?.trim())?;
                d.apply(&p)?;
            } else {
                print!("{}", p.section(&key)?);
            }
        }
        Action::Connections => println!("{}", d.api("GET", "/connections", None)?),
        Action::Close { id } => d.close_connection(&id)?,
        Action::FlushDns => {
            d.api("POST", "/cache/dns/flush", None)?;
        }
        Action::Resolver { address } => {
            let mut p = d.profile()?;
            p.resolver(&address)?;
            d.apply(&p)?;
        }
        Action::RuleGroup { command } => {
            let groups = match command {
                GroupAction::List => d.local_rules()?,
                GroupAction::Add {
                    target,
                    domains,
                    exact,
                    disabled,
                    replace,
                } => {
                    let target = match target.as_str() {
                        "direct" => Target::Direct,
                        "proxy" => Target::Proxy,
                        _ => Target::Reject,
                    };
                    let group = Group::new(&domains.join("\n"), target, exact, !disabled)?;
                    d.edit_local_rules(|groups| {
                        if let Some(index) = replace {
                            ensure!((1..=groups.0.len()).contains(&index), "规则组不存在");
                            groups.0[index - 1] = group;
                        } else {
                            groups.0.insert(0, group);
                        }
                        Ok(())
                    })?
                }
                GroupAction::Set {
                    action,
                    mut indices,
                } => d.edit_local_rules(|groups| {
                    indices.sort_unstable();
                    indices.dedup();
                    ensure!(
                        indices.iter().all(|i| (1..=groups.0.len()).contains(i)),
                        "规则组不存在"
                    );
                    ensure!(action != "first" || indices.len() == 1, "每次只能置顶一组");
                    for i in indices.into_iter().rev() {
                        groups.change(i - 1, &action)?;
                    }
                    Ok(())
                })?,
            };
            println!("{}", groups.json()?);
        }
        Action::Rule { pattern, target } => {
            let mut p = d.profile()?;
            p.exception(
                &pattern,
                match target.as_str() {
                    "direct" => "DIRECT",
                    "reject" => "REJECT",
                    _ => "proxy",
                },
            )?;
            d.apply(&p)?;
        }
        Action::RemoveNode { name } => {
            let mut p = d.profile()?;
            p.drop_node(&name)?;
            d.apply(&p)?;
        }
        Action::Inspect { section } => println!("{}", d.inspect(&section)?),
        Action::Add {
            kind,
            name,
            address,
            user,
        } => {
            let mut p = d.profile()?;
            p.add(
                &kind,
                &name,
                &address,
                &user,
                stdin()?.trim_end_matches(['\n', '\r']),
            )?;
            d.apply(&p)?;
        }
    }
    Ok(())
}
#[test]
fn arguments() {
    Args::command().debug_assert();
    for args in [
        "start --yes",
        "resources",
        "debug --seconds 5",
        "proxy unset",
        "cron enable",
        "completions fish",
        "netbird status --json",
        "nb up --management-url https://example.org",
        "update --all",
        "section dns --set",
        "rule example.com direct",
        "rule-group add proxy example.com other.test --exact",
        "rule-group set on 1 2",
        "rule-group list",
        "resolver 1.1.1.1",
        "inspect groups",
        "remove-node edge",
        "close 0a0b",
        "flush-dns",
    ] {
        assert!(
            Args::try_parse_from(std::iter::once("pixiu").chain(args.split_whitespace())).is_ok(),
            "{args}"
        );
    }
}

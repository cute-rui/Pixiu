# Pixiu 使用指南

从 [main 构建](https://github.com/cute-rui/Pixiu/releases/tag/prerelease) 下载适合设备的文件。桌面包内含 Pixiu 界面、Rust CLI 和两个上游命令行程序。移动端使用系统 VPN 服务。完整平台要求见[安装说明](https://github.com/cute-rui/Pixiu#install)。

## 首次连接

1. 桌面版先把整个目录解压到固定位置。已有 NetBird 后台服务时，打开 Pixiu 即可查看状态。新设备可点“设置服务”。如果系统拒绝安装，请在管理员终端中进入程序目录，先执行 `./netbird service install`，再执行 `./netbird service start`。Windows 使用 `.\netbird.exe`。Linux 和 macOS 可在这两条服务命令前加 `sudo`。日常使用普通用户启动 Pixiu。
2. 点“连接网络”，按浏览器提示登录。“设置 → 管理服务器”读取当前 NetBird 账户的地址。升级旧版 Pixiu 后可在“网络账户”切换账户，再查看该账户的地址和“连接偏好”。手机上单独安装的 NetBird 与 Pixiu 使用独立存储，需在 Pixiu 中另行登录。设置密钥仅用于注册，预共享密钥只显示配置状态。桌面端的连接偏好由 NetBird 服务提供，只读显示。手机首次启动需要授权 VPN。
3. 在“内网”查看设备详情和选择路由。Android 的设备详情可打开 SSH 终端。首次连接普通 SSH 服务器时，请与管理员核对指纹。离开终端会关闭连接。
4. 在“出口”导入受信任的订阅、粘贴 YAML 或添加 SS、SOCKS5、HTTP 节点。手机上请先连接内网再点选出口。Mihomo 和 NetBird 有独立的节点列表，切换列表只查看，点选节点才切换出口。NetBird 的 IPv4、IPv6 默认路由集中在这里，普通网段和域名仍在“内网 → 路由”。切换到另一类出口会停用原出口，已选内网路由不变。Android 重连时自动恢复此前选中的 Mihomo 节点和转发模式。
5. 在“分流”选择规则、全局或直连。可点选 DNS 解析器、添加域名或网段规则，或在“高级配置”维护规则集、代理组、嗅探、hosts 和 YAML。快捷规则优先于已有的宽泛规则。
6. 在“设置 → 活动连接”按目标查找并关闭连接。在“运行日志”选择日志等级和搜索事件。“复制日志”会按时间顺序复制所有匹配记录，包括超出显示上限的记录。分享前请检查日志中的地址和设备信息。桌面版侧栏可直接打开这两页。退出桌面窗口会保留已启动的后台服务。

在“出口 → Mihomo”点节点旁的“测试”，可查看 HTTPS 响应时间。测试先访问 `www.gstatic.com`，失败时通过同一节点访问 `1.1.1.1`，以兼容无法解析域名的 IPv4 出口。只显示返回预期状态码的那次请求耗时，点结果可重测。测试不会改变出口，也不会直连补测。iOS 需先连接 VPN。使用内网节点时请先连上对应的 NetBird 网络。

首次加载 Mihomo 配置时，Pixiu 会先准备 GeoIP 和 ASN 库，使用 GeoSite 的配置还会下载对应规则库。优先尝试订阅里的独立节点，代理尝试失败或达到等待上限后再直连。已缓存的有效文件会复用。下载失败时，未依赖该库的规则仍可使用。

Android 在“分流 → 应用分流”按名称或包名搜索应用，图标从系统读取。选择“排除”或“仅包含”并勾选应用后，点“保存当前”命名情景。点选情景可恢复模式和应用清单。情景仅保存在本机当前账户下，删除情景不会改变当前分流。清单为空时 VPN 仍接管全部应用。

Android 支持 VPN 快捷开关。iOS 可按 Wi-Fi 和蜂窝网络设置按需连接规则。“Wi-Fi 限制”记录需确认的网络，识别 SSID 可能需要系统定位权限。设备管理策略可能锁定部分操作。

## 临时规则组

在“分流 → 临时规则组”点“新建规则组”。只需输入域名，每行一个或用逗号分隔，首个域名自动成为组名。选择“含子域名”或“精确匹配”，再点“直连”“代理”或“拦截”。关闭“启用规则组”可先保存备用。

规则组和开关只保存在本机，重启、切换订阅或恢复配置后仍保留。列表中的开关可以独立切换，也可以整批启停。新组排在最上面，上箭头可将任意组置顶。Mihomo 规则模式下，新连接按列表从上到下匹配，首个命中生效，再匹配订阅规则。内网路由和移动端的 IPv4 限制优先。代理跟随当前订阅的可选代理组。全局、直连模式和 NetBird 出口不使用这些规则。

桌面界面和 CLI 共用本机规则组，序号从 1 开始。以下命令先为两个域名设置代理，再为其中一个子域名单独设置直连。

```sh
pixiu rule-group add proxy example.org other.example
pixiu rule-group add direct api.example.org --exact
pixiu rule-group list
pixiu rule-group set off 1 2
pixiu rule-group set on 1 2
```

## 仅使用 IPv4

在“出口 → Mihomo”点节点的编辑按钮，开启“仅使用 IPv4”并保存。这个选项使用 Mihomo 的 `ip-version: ipv4`。服务器地址写成 IPv4 并不代表节点只能转发 IPv4，因此默认不根据地址推断。

Android 和 iOS 启用该节点或载入明确设置 `ipv6: false` 的配置时，Mihomo 的 DNS 不返回 AAAA 地址。已经缓存或由应用直接指定的公网 IPv6 目标会被快速拒绝，支持 IPv4 的应用可改用 IPv4。纯 IPv6 服务仍需要双栈出口。切换节点时重新从保存的配置生成运行规则，内网路由仍由 NetBird 处理。桌面版的节点选项只控制连接代理服务器时的地址族。

日志中 `dial DIRECT` 表示命中了直连策略。IPv4 的 `no route to host` 或 `i/o timeout` 需要单独检查本地网络、DNS 结果和目标端口。若希望某个域名经出口转发，可在“分流”里为它添加“代理”规则。

## 调试模式

在“运行日志”开启“调试模式”，复现问题后再点一次开关停止。可以筛选、复制或清空记录。调试最长持续 15 分钟，重新开始会替换上一次记录。普通视图会合并相邻且目标、来源主机、规则与原因相同的 TCP 拨号警告。调试视图保留逐条事件，复制按原始匹配记录导出。

调试期间记录 Pixiu 操作及耗时、Mihomo 的详细事件和可用的 NetBird 日志。手机临时启用 NetBird 的跟踪级别，iOS 需先连接 VPN。桌面端读取本机可访问的 NetBird 服务日志，并通过本地控制器订阅 Mihomo。终端可运行 `pixiu debug --seconds 60`，录制结束后输出报告。

Android 排查页面加载失败时，先开启调试，再回到目标应用复现一次，随后停止调试。

1. 点击“按应用”，可按应用名、包名或 UID 搜索。列表优先显示异常记录较多的应用。选择后，搜索、等级、复制和保存文件都只作用于该组。点击“清除筛选”恢复完整时间线。
2. 点“异常”查看警告、错误、拒绝、重置和超时等线索。切回“全部”后搜索连接编号（如 `#42`），对照原始地址、域名、分流规则和连接关闭的先后顺序。日志里的时间为 UTC。
3. `应用→隧道` 和 `隧道→应用` 表示 Android 与本机协议栈之间的方向。`RST` 表示重置，`FIN` 表示一方结束发送，正常连接也会出现。单凭隧道回送的重置无法断定远端服务器重置了连接。耗时和字节从本次首次观察算起，字节包含 IP 头和重传。
4. “系统与未识别”包含底层网络切换、VPN 状态和无法确定归属的事件。Android 10 及以上使用 Mihomo 出口时，从系统查询 TCP 与 UDP 的 UID。共享 UID、系统代查的 DNS、已关闭的短连接、并发复用端口和查询队列拥塞都会限制归属判断。普通 iOS 个人 VPN 无法读取来源应用标识。

调试记录默认只留在内存。Android 网络事件缓冲上限约 2 MiB，iOS 约 360 KiB，桌面最多 4 MiB 或 16000 条，写满后覆盖较早记录。Android 可点击“保存文件”选择位置，导出当前筛选的全部匹配记录，超出剪贴板容量时请使用该功能。清空调试日志不会清除已导出的文件。操作记录不含输入参数。报告会隐藏常见凭据行，但可能包含域名、设备名、IP 和其他敏感信息。分享前请自行检查。停止调试不会删除上游程序原本的日志。

## 资源占用

在“总览”的出口流量下方查看整机内存用量、总量和占用率。CPU 需要两次采样，约一秒后显示首次读数，随后约每四秒刷新。离开总览后停止采样。数据在本机读取，无需连接 VPN，无法获取的项目显示为“—”。

移动端在订阅和网络环境都未变时复用已加载的配置。只有打开活动连接时才会读取逐条连接信息，应用分流关闭时无需加载已安装应用的图标。Android 按 Go 存活堆大小控制增长，iOS 保留扩展原有的回收设置。加载配置、退出调试等操作完成后会检查空闲内存，合并短时间内的回收请求。调试期间会额外保留日志，停止后仅保留可导出的报告。

桌面和 iOS 显示整机 CPU 和 Pixiu 进程的 CPU，Android 显示 Pixiu 进程的 CPU。百分比按全部可用逻辑核心计算。Pixiu 内存按桌面常驻内存、Android 按比例分摊的内存（PSS）和 iOS 物理内存足迹统计，不包含独立运行的服务或 VPN 扩展。iOS 整机已用内存按活跃页、锁定页和压缩页合计。

在终端运行 `pixiu resources` 可查看整机 CPU 和内存。由 Pixiu 启动的 Mihomo 正在运行时，命令还会单列它的 CPU 和内存。

## 检查更新

在“设置”顶部查看当前版本，点“检查更新”查询 GitHub Releases。发现新版后可点“下载更新”打开匹配当前平台和处理器的安装包。下载完成后请核对 SHA256SUMS 并手动安装。iOS 真机包仍需自行签名。

版本号形如 `0.3.0+340b2ae`，加号后是提交哈希前七位。检查会识别正式版本和 main 的滚动预发布。同一版本按发布构建序号比较，重复发布同一提交不会提示更新。检查只在手动触发时访问公开发布列表。

## 配置

桌面版读取系统配置目录下的 `pixiu.toml`，其中 `netbird_binary` 和 `mihomo_binary` 可指定其他可执行文件的绝对路径。默认优先使用同目录下的随包程序，其次是 PATH。新建配置默认只监听本地混合代理端口 7890。TUN 需要系统网络管理权限。不要同时运行占用相同端口的其他程序。

同级的 `pixiu-native/` 保存编辑中的 `profile.yaml`、派生的 `config.yaml`、运行记录、控制器密钥和日志。配置文件与订阅地址可能包含凭据，请勿直接上传。桌面端可另存和恢复本地配置。CLI 的 `pixiu update` 读取 TOML 中的 `remote`。只使用手动配置时可将该字段留空。

## Rust CLI

Run `pixiu --help` or `pixiu COMMAND --help`. The CLI retains the original commands, passes interactive NetBird commands through to the installed binary, and accepts a YAML document or proxy password on standard input.

```sh
pixiu --version
pixiu upgrade --check
pixiu init --yes
pixiu nb status --json
pixiu nb networks list
pixiu discover
pixiu import < profile.yaml
pixiu section dns
pixiu resolver 1.1.1.1
pixiu rule example.org direct
pixiu section rules --set < rules.yaml
pixiu nodes
pixiu test-node West
pixiu save work
pixiu profiles
pixiu restore work
pixiu start
pixiu resources
pixiu select Pixiu West
pixiu connections
pixiu inspect rules
pixiu flush-dns
pixiu stop
```

The Wi-Fi guard requires an explicit `--yes` on a blocked network. The `cron` command records a schedule for the user to install. `pixiu upgrade --check` queries public releases and prints a matching download URL when available. Uninstall removes only the native runtime directory, preserving the shared config. The GUI has no arbitrary shell command field.

## Maintaining the integrations

1. Update the stock NetBird and Mihomo versions and SHA-256 digests in `package.py`. Only the executable members are copied. Refresh the corresponding license text, version expectation in `cli/smoke.sh`, and the mobile Mihomo module pin as needed.
2. Update NSH crate versions together with the exact Android Java revision in the workflow. Review the generated dependency lock before enabling locked builds for a new dependency set.
3. Mobile still depends on the existing Pixiu diversion and subscription APIs in this repository. Pristine upstream NetBird alone lacks this traffic path. Both SDK scripts add small control files to a disposable source copy. Android replaces the application source sets and reuses the service module. iOS stages a separate project with an explicit source list and a guarded provider-message insertion. The build fails if the dispatch anchor changes. Avoid editing vendored trees as part of an interface update.
4. Review the native workflow's screenshots, package audit and test logs. To run the credentialed exit test, choose main in Actions → android-ss after the signed packages are available. This test and netbird-peer share a concurrency group. The CI device credentials stay in the disposable runner and emulator.

The default run tests the configured `sjc` peer. For an independent comparison, enable `runner_exit` after the Linux package is available. This starts a temporary Shadowsocks listener on the build runner's loopback interface and forwards the emulator port through ADB. Pixiu connects to NetBird as usual. The separate check verifies proxy failover, the GitHub database requests and their redirects, node latency, exit selection and reconnection. It cannot establish whether the remote `sjc` service is available.
5. Test VPN entitlements, login, reconnect, managed settings and background operation on provisioned hardware before distributing a store build. The CI simulator launch only verifies the Swift and Rust host connection.

### 通过 DNS 发现订阅

在「出口 → Mihomo → 导入订阅」选择「发现订阅」。Pixiu 读取当前 NetBird 账户生效的管理域名，忽略管理端口和路径。管理地址为 IP 时请手动填写订阅地址。查询只提供候选地址，点选并核对后再按「导入并应用」替换当前配置。

例如，管理服务器为 `https://mesh.example.org:9443/nb` 时，可在 DNS 中发布以下记录。

```dns
_pixiu._tcp.mesh.example.org. 300 IN SRV 10 100 8443 profiles.example.org.
```

目标需可解析，并使用有效的 HTTPS 证书。上例对应 `https://profiles.example.org:8443/pixiu.yaml`。端口为 443 时省略端口号。多条记录按优先级从低到高、同级权重从高到低排列。桌面 CLI 的 `pixiu discover` 输出首个可用地址。


### Android memory comparison in Actions

Pass a successful main `native` run ID as the optional `baseline_run` input to `android-ss`. The job verifies both APK signatures, boots a fresh API 30 emulator for each build on the same runner and connects through the same peer and exit. It adds 6,000 inert domain rules to both profiles, reports the median of five process PSS samples in each of the foreground and background, and probes the exit again while the UI is hidden. Only aggregate measurements are printed. Repeat under the same conditions to distinguish a small difference from allocator and emulator variation.

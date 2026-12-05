# 昆仑 v0.5.0 发布说明

发布日期：2026-12-05

本版本把上游 [`ldjx7/multi-agent-account-manager`](https://github.com/ldjx7/multi-agent-account-manager) 的 `v0.3.0`–`v0.5.0` 干净功能合入「昆仑」，并修复上游 `#21` 安全漏洞。上游项目以 **Apache-2.0** 许可发布，本仓库的架构与实现路径源自该项目，版权归原作者 **ldjx7** 所有；本版本在 Apache-2.0 下继续分发并保留 `LICENSE` 与来源说明，特此致谢。

## 新增能力

- **ChatGPT · Dot 协议通道（上游 v0.5.0）**：设备码 / OAuth 登录、原生会话收发与额度展示。
- **小豆（豆包）协议通道（上游 v0.4.0）**：原生登录、会话与额度同步。
- **Cue 多角色自定义（上游 v0.5.0）**：可为单个 Cue 账号保存 / 删除多套角色设定，并修复多角色串聊天记录的问题。
- **代理池订阅测速（上游 v0.4.1）**：支持订阅导入节点、批量延迟测速与故障自动切换（订阅节点测速需要 sing-box 内核，仓库不内置）。
- **中英文界面切换（上游 v0.4.2）**：设置中可在简体中文 / English 之间切换，并同步系统语言。
- **界面字体缩放（上游 v0.5.0）**：设置中提供滑杆与常用档位，桌面端支持 `Cmd/Ctrl` + `+/-/0`，内置网页同步缩放。
- **内置提示音与通知（上游 v0.5.0）**：crystal / marimba / piano / pop 四套提示音，支持上传自定义音频、测试通知与音量调节。
- **账号列表左侧额度展示（上游 v0.5.0）**、**桌面左侧栏独立折叠与宽度缩放（上游 v0.4.0）**、**移动端即时通讯式三栏布局（上游 v0.4.2）**。
- **Prompt 快捷指令模板**：群聊与直聊输入框键入 `/` 调出模板。

## 修复与加固

- **修复上游 `#21` 安全漏洞（本仓库加固）**：`fetch_media_as_data_url` 原先会把账号完整 `Cookie` 头发往回复中出现的任意 `media_url`，存在会话劫持与 SSRF 风险。现在：
  - 只允许 **公网 HTTPS** 素材地址，拒绝内网 / 回环 / 链路本地 / IPv6 唯一本地地址与 `localhost`、`.local`、`.internal` 等主机，重定向落地同样复核；
  - `Cookie` 只发给该服务自己的登录域名（Muse / Hark / Cue / 小豆 / Dot 各自白名单），第三方 CDN 一律不带登录态；
  - 新增单元测试覆盖白名单、HTTP 与内网地址拒绝。
- 合入上游 Android 打开同步账号闪退兜底、`webpki-roots` TLS 修复、macOS DMG 打包重试、Windows 切号卡顿与 iPhone 横屏适配等修复。
- 继续不采纳上游的 Android 全域明文 HTTP 配置与 iOS `NSAllowsLocalNetworking` 放宽；局域网同步仍由 Rust 侧逐请求校验。
- 继续剔除上游的交流群二维码、QQ / 微信群号与 Telegram 群链接等推广内容，不随包分发。
- 更新源仍锁定 `idukang/genjudi`，`validate_download_url` 只放行本仓库 Releases 与 GitHub 官方资产 CDN。
- `scripts/fetch-sing-box.mjs` 增加对 sing-box 发布资产的 SHA-256 校验。

## 兼容性

- 包名 `com.idukang.genjudi`、应用名「昆仑」、仓库与更新源均未改动，可直接覆盖安装并在客户端内检查更新。
- Android 继续使用同一签名证书，覆盖升级不会丢失账号数据。
- 106 条 Tauri 命令在前端 `invoke`、`generate_handler!`、`build.rs` 与 `capabilities/*.json` 四处保持一致。

## 已知限制

- 代理池「订阅节点」测速需要内置 sing-box 内核；当前 CI 工作流未下载该二进制，相关节点会提示不可用，HTTP / SOCKS5 代理与代理池其它能力正常。
- 站点适配规则为启发式选择器，各站点改版后可能需要在「站点规则」中微调。
- WebDAV 与协议通道只做了代码与构建验证，具体账号与站点的真实表现需真机验收。

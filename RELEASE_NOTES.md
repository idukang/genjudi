# 昆仑 v0.6.1 发布说明

发布日期：2026-12-07

本版本修掉安卓端 **Cue 浏览器授权回调丢失** 的老毛病，并把「新增账号」升级为覆盖 **15 家主流网页版 AI** 的一键目录（另留 Pickle 占位）。项目源自 **Apache-2.0** 许可的开源项目 [`ldjx7/multi-agent-account-manager`](https://github.com/ldjx7/multi-agent-account-manager)，版权归原作者 **ldjx7** 所有；本仓库继续在 Apache-2.0 下分发并保留 `LICENSE` 与来源说明，特此致谢。

## 1. 安卓 Cue 登录回调不再丢单

问题现场：浏览器里过了人机验证、用 Google 登录成功，跳回「昆仑」后账号却仍是「待登录」，界面连错误提示都没有。

- **回调先落内存再发事件**：`AccountSessionCoordinator` 收到 `cue://` / `cuedev://` / `hark-desktop://` 回调后先写入 `pendingOAuthCallbackUrl`，再尽力走事件通道；不再因为「通道看起来在」就丢掉回调。
- **原生侧可主动领取**：新增 `consumePendingOAuthCallback`（Android 插件命令）与 `poll_mobile_oauth_callback`（Tauri 命令，ACL 已放行）。App 回到前台、冷启动、以及发起 Cue 浏览器授权的 11 分钟等待窗口内，每秒都会领取一次回调。
- **双通道去重**：事件通道与轮询可能同时送达同一个回调，Rust 侧按「URL + 120 秒」去重，不会重复写登录态。
- **失败必有原因**：token 解析或校验失败时，`notice` 与账号页错误都会写入并推送，既弹顶部提示，也直接显示在 Cue 授权面板里；同时清掉「等待浏览器授权」状态。
- **回调解析更宽容**：`cue://login-success?token=`、`#token=`、`#/callback?access_token=` 都能识别，参数名支持 `token` / `login_code` / `cue_session_id` / `session_id` / `access_token`，百分号还原保留 `+`，并照旧校验 `nonce`。
- **少过一次人机验证**：手机端点开 **未登录** 的 Cue 账号时，不再先开内置网页（在里面点 Google 登录必然被系统策略弹到浏览器），直接留在管理页弹出「打开默认浏览器登录 / 粘贴 Token」面板；一次授权即可完成。

## 2. 更多主流 AI 平台（15 家，一键添加）

「+」菜单新增「🌐 更多主流 AI 平台（15 家）」，按 **国际主流 / 国内主流** 分组，点一下即建好「独立网页容器 + 待登录账号」，可用于单聊与多 AI 群聊，登录态互不串号：

- **国际主流（8）**：Claude、Gemini、Grok、Perplexity、Poe、Microsoft Copilot、HuggingChat、Wabi
- **国内主流（7）**：DeepSeek、Kimi、通义千问 Qwen、腾讯元宝、智谱清言、文心一言、MiniMax 海螺
- **自定义网页 AI 站点**：目录底部仍可进入自定义表单，接入任意 HTTPS 网页版
- **Pickle（预留占位）**：显示「预留占位 · 暂未开放外部入口」，点击只给一行说明，不会生成无法登录的账号

每家预设都带官方入口、官网、登录跳转域名（Google / 微软 / 微信 / QQ / 百度 / 阿里等）、品牌色徽标与中英说明；已添加的平台再次进入目录会变成「新增账号」，可直接添第二个号。桌面「通讯录」工具栏与手机「联系人」页也各有一个入口。

### 接入方式与边界

- 复用既有「自定义隔离网页站点」机制：每个账号一个独立 WebView Profile，可单独绑代理、单独导入 Cookie，群聊里按账号引用。
- 未新增 ProviderId 枚举，不改变存储、同步包与更新源格式；旧数据可直接读取。
- 安卓端 Google 账号登录仍会被系统策略交给浏览器（Google 拒绝内嵌 WebView 登录），预设说明里已写明：优先用邮箱 / 手机号登录，或登录后导入 Cookie。

## 兼容与安全

- Tauri 命令从 118 条增至 **120 条**，`lib.rs` / `build.rs` / `capabilities/manager.json` / 前端调用四处一致。
- Android `versionName=0.6.1`、`versionCode=6010`（显式写入 `bundle.android.versionCode`），包名 `com.idukang.genjudi` 不变，可用同证书覆盖升级。
- 未改动 `.github/workflows/release.yml`；未引入任何明文 HTTP 放行、遥测或第三方中转。
- 预设外链只指向官方域名，无返利 / UTM / 邀请参数（`tests/web-presets.test.mjs` 与 `validateWebPresetCatalog` 双重校验）。

## 许可与致谢

继续遵循 Apache-2.0，保留上游 `LICENSE`、来源说明与致谢；本版本未新增第三方依赖。

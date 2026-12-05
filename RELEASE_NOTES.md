# 昆仑 v0.5.1 发布说明

发布日期：2026-12-05

本版本把上游 [`ldjx7/multi-agent-account-manager`](https://github.com/ldjx7/multi-agent-account-manager) 的 `v0.5.1` 干净功能合入「昆仑」（上游提交 `34a27696`）。上游项目以 **Apache-2.0** 许可发布，本仓库的架构与实现路径源自该项目，版权归原作者 **ldjx7** 所有；本版本在 Apache-2.0 下继续分发并保留 `LICENSE` 与来源说明，特此致谢。

## 新增能力

- **多后端零信任云端自动同步（上游 v0.5.1）**：同步面板从单一 WebDAV 升级为「云端自动同步」标签页，可选四种私有存储后端：
  - **WebDAV**（坚果云 / Nextcloud / AList / OpenList / NAS）；
  - **GitHub 私有 Gist**（填入带 `gist` 权限的 PAT，Gist ID 留空首次上传自动创建）；
  - **自建 Cloudflare Worker 持久化槽位**（`relay-worker/` 新增 `/v1/cloud/:slot`，按 `X-Sync-Token` 令牌绑定，密文分块存储）；
  - **自定义 HTTP 端点**（支持 `GET/PUT`，适配 S3 / R2 预签名或自建文件接口，可自定义认证头）。
- **无感自动同步**：启动时自动拉取、登录 / 导入 Cookie 后即时加密推送、切回前台或切到失效账号时自动拉取恢复、后台定时推送；合并按单账号登录时间戳判断，避免旧数据覆盖最新登录态。
- **配置二维码跨端绑定**：可生成 `genjudi-cloud-cfg://v1/…` 配置串与二维码，另一台设备扫码即可绑定同一后端与加密口令（兼容上游旧版 `maam-cloud-cfg://` 配置码导入）。
- **失效账号快速恢复入口**：账号列表与群聊页补充失效账号的「清理重登」、自定义站点快捷删除等入口。
- **全端国际化完善（上游 v0.5.1）**：Android / iOS 原生插件的错误提示、更新下载进度、扫码与授权弹窗全部跟随中英文切换，语言选择在原生侧持久化。

## 行为变化

- **「同代理仅保活当前账号」默认关闭**（上游 v0.5.1）：升级后默认恢复全量后台预热保活；需要防同 IP 限流时在设置中手动开启。
- 移除上游 Hark 亮色模式 Hook（本仓库此前也未采用，此项仅对齐上游代码）。
- 同步面板的旧「WebDAV 云同步」标签页并入「云端自动同步」，已保存的 WebDAV 地址、账号与加密口令继续沿用，无需重新填写。

## 修复与加固

- **保留本仓库 `#21` 安全加固**：素材地址仅允许公网 HTTPS、账号 Cookie 只发给该服务自己的登录域名，相关单元测试继续通过。
- **移动端网络桥按需扩权、边界不变**：为了让手机端也能用云端同步（WebDAV 上传需 `PUT`、Gist 更新需 `PATCH`、探测需 `HEAD`），Android / iOS 原生桥放开到 `GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS/MKCOL/PROPFIND` 与 16 MiB 响应上限；但地址策略仍是**公网只许 HTTPS，明文 HTTP 只放行 localhost / 私有网段**，且 HTTP 重定向到非 HTTPS 仍被拒绝。该桥只供 Rust 侧在逐条校验 URL 后调用，不向页面脚本暴露。
- **品牌与来源清理**：新合入代码中的上游作者标识、个人网盘路径示例与 Gist 描述统一改为「昆仑 / Genjudi」；配置码前缀改为 `genjudi-cloud-cfg://`，默认同步文件名保持 `genjudi-sync.genjudi`；继续剔除交流群二维码等推广内容。
- 更新源仍锁定 `idukang/genjudi`，`validate_download_url` 只放行本仓库 Releases 与 GitHub 官方资产 CDN。

## 兼容性

- 包名 `com.idukang.genjudi`、应用名「昆仑」、仓库与更新源均未改动，可直接覆盖安装并在客户端内检查更新。
- Android 继续使用同一签名证书，覆盖升级不会丢失账号数据与已保存的 WebDAV 配置。
- **113 条 Tauri 命令**在前端 `invoke`、`generate_handler!`、`build.rs` 与 `capabilities/manager.json` 四处保持一致（新增 6 条云同步命令）。
- `WebDavConfig` 新增字段全部带 serde 默认值，旧版配置文件可直接读取。

## 已知限制

- 代理池「订阅节点」测速需要内置 sing-box 内核；当前 CI 工作流未下载该二进制，相关节点会提示不可用，HTTP / SOCKS5 代理与代理池其它能力正常。
- 云端同步的四种后端只做了代码与构建验证；真实 WebDAV / Gist / Worker / S3 凭据联调需真机验收。
- 站点适配规则为启发式选择器，各站点改版后可能需要在「站点规则」中微调。

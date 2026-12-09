# 昆仑 v0.6.5 发布说明

发布日期：2026-12-08

这一版修的是 v0.6.4 真机里暴露的第二层问题：**手机时钟比 Cue 服务端快了几十秒时，回复会在 WebSocket 和 HTTP 对账两条路上被同时判成「旧消息」丢掉**；同时补上后台监听器与群聊之间的回流，让「通知栏已经收到回复、群聊卡片还停在思考中」不再发生。项目源自 **Apache-2.0** 许可的开源项目 [`ldjx7/multi-agent-account-manager`](https://github.com/ldjx7/multi-agent-account-manager)，版权归原作者 **ldjx7** 所有；本仓库继续在 Apache-2.0 下分发并保留 `LICENSE` 与来源说明，特此致谢。

## 1. 真机现象（v0.6.4）

2026-12-08 21:40 在「群聊 1」里向 `@Hellan`（Hark）与 `aishiipu@gmail.com`（Cue）发「测试」：Hark 11 秒内正常回复；安卓通知栏立刻弹出 `Cue · aishiipu@gmail.com` 的「收到，测试消息看到了 😊」（来自后台常驻的 `run_cue_session_listener`）；但群聊里那张 Cue 卡片仍停在「思考中… / 已收到问题，正在组织思路…」，连「输入中…」都没进。

## 2. 根因：手机本地时钟快于服务端时钟，双向静默丢消息

发送时是拿**手机本地时钟**当基准的：

- WebSocket 增量过滤只容忍 2 秒偏差（`ts < send_started_ms - 2_000` 即丢弃）；
- HTTP 对账的时间下界只容忍 5 秒（`floor = since_ms - 5_000`）；
- 「同步回复」按钮同样是 5 秒。

手机时钟只要比 Cue 服务端快 5 秒以上，这条回复在三条路上就全被当成「发送前的旧消息」丢掉；而后台监听器走的是会话快照扫描、不比对手机时钟，所以通知栏照常弹出——这正是「通知有全文、卡片不动」的成因。

## 3. 修法

### 3.1 用服务端时钟做「本轮新回复」的下界

- `send_and_stream_reply_with_meta` 在发送前那次 `getSessionView` 快照里，一并记录 `snapshot_ok` 与 `pre_send_max_ts`（快照中最新一条消息的时间戳，**服务端自己给的时钟**）。
- `CueStreamAccumulator` 与 HTTP 对账（新增 `pick_new_assistant_reply_after`）在快照成功时，以 `pre_send_max_ts` 为下界、以发送前已知消息 ID 排除历史，**完全不依赖手机时钟**：手机快 30 秒、快 5 分钟都不影响。
- 只有当快照失败、只能退回手机时钟时，才使用本地发送时间做下界，并把容忍度从 2/5 秒放宽到 **120 秒**。

### 3.2 「同步回复」也能稳稳捞回

`sync_cue_group_reply` 的时间下界同样放宽到 120 秒，并跳过群聊里已经被其他卡片占用的 `remote_id`，避免把同一条回复填到两张卡片上。

### 3.3 后台监听器 → 群聊回流

`run_cue_session_listener` 收到同会话回复时，除了写进单聊记录并弹通知，还会回流到群聊里仍在等这条回复的卡片：

- 只认**同一个 Cue 账号 + 同一个 session_uid**（群聊绑定 thread → 角色 `cue_agent_uid` → 账号默认 Manus 会话，与 `resolve_session_uid` 同序解析）；认不出会话就宁可不填，绝不跨会话串台。
- 只动「发送中 / 输入中 / 空的失败卡片」，并要求回复时间晚于该卡片的提问（同样容忍 2 分钟时钟偏差）。
- 群聊回合最后以「Cue 尚未返回可见回复」收尾时，如果卡片已经被回流填了内容，不再覆盖成错误。

## 4. 顺带修掉的一个真实旧 bug：配置备份校验和永远对不上

普通 JSON 配置的导出 / 导入这条链路里，`build_bundle` 对「结构体字段顺序」的序列化取 SHA-256，而 `parse_and_verify` 把 payload 反序列化成 `Value` 后按**字典序**重新序列化再比对——两边永远不一致，等于**自己导出的备份自己校验不过**（`config_bundle` 的往返单测一直是红的，只是因为测试代码本身编译不了而长期没被发现）。现在导出端也按同一规范形式（`Value`）取哈希，导出→导入恢复的往返单测转绿。

> 说明：此前导出的备份文件里存的是旧算法的校验和，本来就无法通过校验；本次修复让**新导出**的备份可以被正常导入。

## 5. 测试

本版首次在本地真正跑通 Rust 单测（`cargo test --lib`）：**138 条全绿**。新增 4 条针对本问题的单测：

- `phone_clock_30s_ahead_keeps_reply_over_ws_and_http`：手机时钟快 30 秒时，WebSocket 增量与 HTTP 对账都能认出新回复；
- `snapshot_floor_uses_server_clock_not_phone_clock`：手机时钟快 5 分钟时，快照下界仍挡掉更早的旧事件、放行本轮回复；
- `snapshot_failure_widens_local_clock_tolerance_to_2min`：快照失败时容忍 90 秒偏差；
- 并把 3 条旧夹具的时间戳改成真实 epoch 毫秒（`normalize_ts_ms` 会把小数值当秒放大，旧夹具因此失真）、对齐 2 条随 v0.5.2 提示词改版失效的断言，让整个测试 crate 能编译。

## 工程与兼容

- 未改动 `.github/workflows/release.yml`：Android 正式签名（证书指纹 `6dc59ece…22d19b`）、资产名 `account-manager-*`、`latest.json` 自动更新链路全部保持。
- Tauri 命令仍为 **116 条**，`invoke` / `generate_handler!` / `build.rs` / `capabilities` 四处一致，本版没有新增或删除命令。
- Android `versionName=0.6.5`、`versionCode=6050`，包名 `com.idukang.genjudi` 不变，可用同证书覆盖升级，不丢数据。
- 没有新增任何外部请求：对账仍只读 Cue 自己已登录的会话（`api.manus.im`），沿用原有 Cookie 白名单与代理设置。

## 仍然已知的限制

- 容器里没有实体安卓机，WebSocket 丢帧、各站点风控、通知延迟这类现象仍需真机确认；`MAAM_CUE_TRACE=1` 可打开协议轨迹日志（本版会额外打印 `reply floor=… snapshot_ok=… pre_send_max_ts=…`）。
- 群聊回流只覆盖「同一账号 + 同一会话」的卡片；如果你在群里用的 Cue 角色会话与单聊默认会话不同，回流不会介入（后台监听器也只听得到默认会话）。

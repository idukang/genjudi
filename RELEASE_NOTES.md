# 昆仑 v0.6.4 发布说明

发布日期：2026-12-08

这一版只做一件事：**把「Cue 已经回了、群聊卡片却永远停在思考中」真正修掉**。v0.6.3 加的 HTTP 对账本身没错，但它挂在了「等 WebSocket 帧超时」这条路上，而 Cue 的实时通道几乎不停地在推心跳帧——于是对账一次都没跑过。项目源自 **Apache-2.0** 许可的开源项目 [`ldjx7/multi-agent-account-manager`](https://github.com/ldjx7/multi-agent-account-manager)，版权归原作者 **ldjx7** 所有；本仓库继续在 Apache-2.0 下分发并保留 `LICENSE` 与来源说明，特此致谢。

## 1. 根因一：4 秒对账被 Socket.IO 心跳饿死

真机现象（v0.6.3）：给 Cue 发「晚上好」后约 23 秒，手机通知栏已经弹出全文「又碰面啦，晚上好呀，Angela 😊」，但群聊卡片到 52 秒后仍停在「思考中…／已收到问题，正在组织思路…」。

原因：发送后的等待循环是「先等一帧 WebSocket，等超时了顺手看一眼 HTTP 对账」。可 Cue 的 Socket.IO 连接持续推送 `2` 心跳（以及别的会话的帧、状态帧），`ws.next()` 几乎总是立刻返回，**循环永远进不到超时分支**，HTTP 对账与 90 秒静默上限双双失效——卡片于是无限转圈。

- **对账改成独立分支**：等待循环重构为 `tokio::select!`，HTTP 对账挂在独立的 `tokio::time::interval(4s)` 计时器上，与心跳/帧完全解耦；`biased` 让计时器优先于持续涌入的心跳帧。心跳再密，对账也照常每 4 秒跑一次。
- **心跳不再续命**：只有「本轮会话的事件真的改写了内容」或「HTTP 对账看到新回复」才算活动；`2` 心跳、ack、别的会话的帧一律不算。属于本会话的 `statusUpdate / chat / chatDelta` 仍算活动，长任务（Cue 在后台跑工具、持续「运行中」）不会被 90 秒静默上限误杀，仍由 600 秒总上限兜底。
- **定稿判定不变**：连续两次对账看到同一条、同样长度才算终稿，避免把半截内容写进卡片；对账首次看到内容时先把文本推给卡片（状态从「思考中」变「流式输出」），用户不必等到定稿才看到东西。

## 2. 根因二：时间戳单位不一致，回复被判成「陈年旧消息」

同一次故障里，实时帧其实到过客户端，却被过滤掉了：新鲜度判断拿事件时间戳与本地毫秒时钟比较，而接口某些分支给的是**秒**——`1_765_000_000 < 1_765_000_000_000 - 2000` 恒成立，于是本轮回复被判成「发送前的旧消息」丢掉；HTTP 对账那边的「发送后新消息」过滤（时间下限）也会同样失败。

- 新增 `normalize_ts_ms`：小于 1e11 的时间戳按秒换算成毫秒，毫秒/微秒原样保留，实时帧与会话快照两条路径统一使用。
- 效果：实时通道与 HTTP 对账现在对同一条回复给出一致的判断，任一路径先到都能落进卡片。

## 3. 群聊状态机核对

复核 `session_manager.rs` 的群聊轮次：Cue 一旦返回回复，卡片会立刻从 `Sending/Streaming` 转为 `Done` 并落盘、推送新的 `ManagerSnapshot` 给前端；本次未改动该逻辑，只确认了对账路径能走到这里。

## 4. 新增测试（在线路层证明不会饿死）

- `http_reconcile_fires_while_heartbeat_frames_never_stop`：假 WebSocket 每 20ms 推一帧 `2` 心跳，断言 HTTP 对账在此期间照常跑了 ≥4 次、静默兜底仍然会触发、心跳仍回了 `3`。
- `http_reconcile_returns_reply_even_when_ws_only_sends_pings`：只有心跳、没有任何回复帧时，对账仍能在第三次（约 3×间隔）拿到回复并定稿。
- `session_status_frames_keep_a_long_turn_alive_and_still_poll`：本会话的 `statusUpdate running` 会让轮次保持存活到总上限，且对账不停。
- `ws_stream_close_ends_the_drive_loop`：连接关闭即结束，不会挂在计时器上。
- `session_view_in_seconds_still_counts_as_new_reply`：会话快照给秒级时间戳时仍能认出本轮新回复。

## 工程与兼容

- 未改动 `.github/workflows/release.yml`：Android 正式签名（证书指纹 `6dc59ece…22d19b`）、资产名 `account-manager-*`、`latest.json` 自动更新链路全部保持。
- Tauri 命令仍为 **116 条**，`invoke` / `generate_handler!` / `build.rs` / `capabilities` 四处一致，本版没有新增或删除命令。
- Android `versionName=0.6.4`、`versionCode=6040`，包名 `com.idukang.genjudi` 不变，可用同证书覆盖升级，不丢数据。
- 没有新增任何外部请求：对账仍只读 Cue 自己已登录的会话（`api.manus.im`），沿用原有 Cookie 白名单与代理设置。

## 仍然已知的限制

- 容器里没有实体安卓机，WebSocket 丢帧、各站点风控、通知延迟这类现象仍需真机确认；`MAAM_CUE_TRACE=1` 可打开协议轨迹日志（会打印对账次数与退出原因）。
- 若某轮 Cue 回复在上限（600 秒）内既没进实时通道也没进会话快照，卡片会给可读错误，并可用「同步回复（不重发）」再拉一次。

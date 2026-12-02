# 原子性 / 事务性 / 幂等性审查 — UUMail-Client Rust 后端

范围：`crates/uumail-core/**`、`apps/desktop/src-tauri/**` 中所有"远端写 + 本地缓存写"或"多步远端写"的路径。这里说的**后端**指 uumail-client 的 Rust/Tauri 后端；邮件服务器一律称 **UUMail-Server**。

本审查由 Claude 完成，并非独立的安全公司。

## 总体结论

- 邮件引擎的主要风险集中在：`move_to` / `move_jmap`、`delete_forever`、`mark_spam`、`set_flags`、`snooze/unsnooze`，以及规则触发的 `fileinto` 之后的缓存收敛。
- 绝大部分 JMAP `/set` 是 **last-write-wins**，只有 UserSettings / Signatures 用 `ifInState`；DAV 对象的 PUT/DELETE 多数有 `If-Match`/`If-None-Match`。
- 本地邮件缓存（SQLite）在远端成功后写入，通常没有事务性回滚；但失败后可依靠后续 `sync_emails` 收敛——前提是 state 未推进。
- 日历 / 通讯录没有持久化的事件/联系人缓存，主要靠内存列表失效重新从远端读；风险集中在**跨日历 / 跨地址簿移动的两步远端写**（PUT 成功、DELETE 失败会留下两份）。
- `send_later` / submission 路径是当前幂等保护最强的范例（`MaybeSent`、cancel 复核、held outbox），可作为其它写路径的参考。

## Findings（按优先级）

### P1 — 必须尽快修

| ID | 路径 | 位置 | 问题 |
|---|---|---|---|
| M-1 | `move_jmap` | `engine.rs:2232-2237` | 远端 `move_emails` 成功后本地 `store.set_folder` 失败会留下"远端已移动、本地未更新"；下次 `move_to` 因本地已是目标而跳过，永不自愈。无 `ifInState`、无回滚。 |
| M-2 | `mark_spam` | `engine.rs:1043-1071` | 已修顺序（先 move 再设 `$junk`），但 `$junk` 关键字错误被忽略，可能出现"已移到 Junk 但学习标记丢失"。 |
| M-3 | `set_flags` / `mark_all_read` | `engine.rs:942-1018` | 本地先改、远端后改；有 `pushed` 集合做精确回滚（只回滚未同步的 id），设计正确。残留风险：后台 sync 并发写同一批本地标志时可能覆盖回滚值。降级为观察项。 |
| M-4 | `delete_forever` | `engine.rs:2242-2286` | 远端分块删除，中途失败会远端部分删除、本地仍保留；`notFound` 吞掉让重试安全，但成功后本地写失败只能靠同步兜底。 |
| C-1 | `update_event` 跨日历移动（DAV） | `calendar_ops.rs:778-806` | PUT 到新日历成功、DELETE 旧对象失败 → 两份事件；重试因 `If-None-Match: *` 冲突无法自动收敛。 |
| C-2 | `update_contact_card` 跨地址簿移动（DAV） | `contacts_ops.rs:698-725` | PUT 新地址簿成功、DELETE 旧卡失败 → 两份联系人；重试冲突。 |
| C-3 | `respond_to_invitation` 本地副本 + REPLY | `invite_ops.rs:494-538` | 状态写成功但 REPLY 邮件发送失败 → 状态已变、无去重，用户重试会发重复回复。 |
| B-1 | `import_birthdays` DAV 分支 | `birthday_ops.rs:281-360` | 卡片写成功、事件删除失败 → 结果仍计入 imported，不回滚、下次可能重建。 |

### P2 — 应修 / 明确取舍

| ID | 路径 | 问题 |
|---|---|---|
| M-5 | `drop_blocked` | 屏蔽发件人的邮件已写本地 Inbox，再异步移到 Junk；失败只 warn。 |
| M-6 | `snooze` / `unsnooze` | 多步远端写无整体回滚；JMAP 本地缺失分支按 Message-ID 查找提供重试能力，但多设备同时到点会重复执行。 |
| F-1 | `create_folder` / `rename_folder` | JMAP 无 `ifInState`，并发/重试可能重复创建或同名冲突。 |
| F-2 | `delete_folder` / `empty_folder` | `drain_mailbox` 最多 400 轮，中途失败部分迁移，靠重试收敛。 |
| D-1 | `save_draft` | upload → import → 按 Message-ID 删除旧草稿；超时重试可能重复草稿，并发设备可互相删除。 |
| C-4 | Cloud 事件/联系人跨文件夹移动 | POST 副本 → DELETE 原件，无回滚；Graph 无 etag。 |
| C-5 | `create_event` / `create_contact_card` | 每次生成新 UID，超时重试产生重复对象。 |
| S-1 | `save_mail_rules` | blob upload → SieveScript/set → activate；无 `ifInState`，多设备互相覆盖。 |
| S-2 | `save_user_settings` / Signatures | 有 `ifInState`，是最稳的写路径；可推广其模式。 |

### P3 — 基本安全 / 可接受

- 单步 JMAP `/set`（vacation、masked address、profile picture 等）：最多最后写入胜，无跨步事务。
- DAV 对象 DELETE 带 etag 且 404/Gone 视为成功：删除幂等。
- `send` / `send_later`：`MaybeSent` 防止不确定失败重发，是目前最成熟的幂等模型。
- 本地签名：`store` only，无远端写。

## 建议修复顺序

1. **M-1**：`move_jmap` 失败补偿——本地 `set_folder` 失败时把远端 mailbox 改回原值，或者按 Message-ID 让 sync 强制纠正；更稳的是提供"本地写失败也视为已移动，下轮 sync 从远端覆盖本地"。
2. **M-3 / M-4**：`set_flags` 与 `delete_forever` 加入 per-account 成功集合，避免跨协议部分成功时错误回滚。
3. **C-1 / C-2 / C-4**：跨容器移动统一成"复制 → 校验 → 删除"，删除失败时记录待清理项，重试时先查目标是否已存在，存在则只删源（幂等收敛）。
4. **C-3**：邀请回复加去重（同一 event UID + 参与状态 + 收件人），避免重复 REPLY。
5. **M-6 / F-1 / F-2 / D-1**：补条件写（`ifInState` / etag）或幂等键。

## 需要用户确认

### 实证结论（代码级确认）

| ID | 确认结果 | 是否需要改客户端代码 |
|---|---|---|
| M-1 `move_jmap` | 真问题，但触发概率低（本地 `store.set_folder` 是单条 SQLite UPDATE；失败后永久不一致） | **已修**：本地写失败时删掉该行，下一轮 sync 按服务器重建 |
| M-3 `set_flags` | **误报降级**：有 `pushed` 集合精确回滚，且同一账号只会走 JMAP 或 IMAP 之一 | 不需要 |
| M-4 `delete_forever` | 安全：`notFound` 被视为成功，重试可收敛 | 不需要 |
| C-1 跨日历移动 | 真问题：PUT 成功 + DELETE 失败 → 双份；PUT 用 `If-None-Match: *`，重试 412 无法自愈 | **已修**：PUT 前按 UID 检查目标是否已是本对象，是则跳过 PUT 直接删源，重试可收敛 |
| C-2 跨地址簿移动 | 真问题：与 C-1 完全同构 | **已修**：同 C-1（vCard UID） |
| C-3 邀请回复 | 真问题：副本已改、REPLY 发信失败 → 用户重试会重复发 REPLY（参与者收到两封） | **已修**：`invitation_replies` 表记录已发出的 PARTSTAT，同状态重试不再发信 |

1. 修复范围：先做 P1 全部，还是先从邮件 M-1~M-4 开始？
2. 对"远端成功、本地失败"的策略选哪种：
   - A. 远端回滚（把邮件移回原文件夹）
   - B. 本地以远端为准（记录 dirty，下次同步强制覆盖本地）
   - C. 提示用户并处理冲突
3. 日历 / 通讯录跨容器移动是否允许"暂时留两份并后台清理"，还是要强事务？HTTP 协议下强事务不可得，只能靠幂等收敛。

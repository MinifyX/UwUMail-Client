# RSS / 订阅：待办与状态（2026-12-08）

用户提出的六项，按提出顺序记录。状态：done / partial / todo。

## 1. Windows .38 版「设置」里没有 AI 助手入口 — partial

**现象**：Windows 上 26.12.38 的设置列表里看不到「AI 助手」。

**原因**：`visibleSections()` 只有在 `assist_scopes()` 返回至少一个 scope 时才显示该项；
scope 列表为空（查询失败、账号未就绪、或该构建没有可选 provider）时整项被隐藏，
用户因此没有任何入口去配置 provider。

**已做**：`assistant` 不再依赖 scope 是否存在——页面自己会说「还没有配置服务商」，
并提供添加入口。`labels` 仍要求服务器支持。

**待确认**：Windows 上重新打开设置是否出现该入口；若出现但页面为空/报错，说明
`assist_scopes` 命令在该机器上失败，需要看 `uumail-desktop.log` 里的 assist 相关错误。

## 2. 订阅列表「显示数据不一致」+ 加载慢 — done

**现象**：① 列表标题旁的数字与侧栏数字偶发不一致；② 一次标 100 条已读后，
加载下一批 100 条很慢；③ 希望预取（lazy load）与本地库优化。

**已知**：标题数字已改为取服务器 counters（与侧栏同源），但**分页/刷新时机**仍会让两者
短暂错开；翻页时是一次性 `LIMIT 100` 查询 + 逐条写 FTS，慢在 SQLite 写入与 FTS 重建。

**已做**：滚到列表底部前 400px 自动加载下一页（桌面 + 手机，上限 500）；表头改为
「已加载 X / 共 Y」；新增索引 `feed_entries(account_id, feed_id, seen, published_at DESC)`。

**已做**：`save_feed_entries` 的 FTS 改为整批一次 `DELETE ... IN (...)` + `INSERT ... SELECT`，
一页 100 条从 100 条小语句变成 2 条；计数统一走 counters，表头显示「已加载 X / 共 Y」。

## 3. RSS 源的 favicon 显示在源列表 — done

**现状**：`feeds` 表已存 `icon_id`（Miniflux 的图标 id），但没有抓取与渲染。

**已做**：同步时每次抓最多 20 个图标（`GET /v1/icons/{id}`）→ 存 `feeds.icon` BLOB；
`feed_tree` 以 `data:image/png;base64,…` 下发；桌面侧栏与手机源列表渲染 16–20px 圆角图标，
没有图标时回退通用 feed 图标。

## 4. 分类名 / 源标题上「全部设为已读」（右键 + 长按）— done

**已做（桌面）**：`FeedNav` 的分类行与源行右键弹出「全部标为已读 / 把整个分类标为已读」，
带数量确认，走 `PUT /v1/categories|feeds/{id}/mark-all-as-read`。

**已做（手机）**：分类行与源行支持**长按 500ms**（并同时响应 `contextmenu`）→ 与右键相同的
数量确认 → `mark-all-as-read`；左滑按钮仍保留。

## 5. 手机上「邮件视图」左右滑动作可配置 — 已有，无需改动

**现状**：`state/settings.ts` 有 `SwipeAction`（read/archive/spam/trash/flag/snooze）与
`SwipeRow`，但设置里没有暴露「左滑/右滑」的选项界面。

**核查结果**：设置里已经有「向右滑动 / 向左滑动」两个下拉，选项正是归档、删除、垃圾邮件、
标记（收藏）、已读/未读、稍后提醒、无；`MobileList` 读同一份 `swipeLeft`/`swipeRight`。
不需要新增代码。

## 7. 切换文章后 AI 摘要/翻译要清空 — done

`FeedsView` 的 `openArticle()` 与 `MobileFeeds` 的 `show()` 在切换文章（或关闭）时一并
`setAssist(null)`，上一篇文章的摘要/译文不会再残留。

## 6. 文章详情收藏按钮的星标颜色 — done

已收藏 = **琥珀色（`text-amber-400`）**，未收藏 = 灰；桌面与手机一致（提交 `d067576`）。

---

## 版本

这些改动累计到 **26.12.39**（未发布）：移除列表里的「1 min」阅读时长、AI 助手入口常驻、
收藏星标变黄。其余四项（2/3/4-手机/5）尚未实现。

---

# 下一版（26.12.40）待做：密码更新

服务器上改了密码后，客户端目前**没有更新密码的入口**（`signInAgain` 只覆盖 OAuth，`uumailSignInAgain`
只覆盖 UUMail app password）。密码账户的 `account.status` 只会停在 `{state:"error"}`。

计划：
1. 引擎 `set_account_password(account_id, password)`：先真连一次验证（IMAP login / JMAP connect），
   成功才写入密钥链、清掉错误状态、触发同步；失败返回 `auth_failed`，旧密码不动。
2. `AccountStatus` 的错误里区分认证失败（例如加 `authFailed: true`），避免网络错误也弹窗。
3. 前端：监听 `account:status`，认证失败且是密码账户时弹「服务器拒绝了 {{email}} 的密码，请输入新密码」；
   设置 → 账户 里每个密码账户加「更新密码」按钮。
4. 单测：验证失败不改密钥链、成功后状态清空并同步。

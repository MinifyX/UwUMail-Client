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

## 2. 订阅列表「显示数据不一致」+ 加载慢 — todo

**现象**：① 列表标题旁的数字与侧栏数字偶发不一致；② 一次标 100 条已读后，
加载下一批 100 条很慢；③ 希望预取（lazy load）与本地库优化。

**已知**：标题数字已改为取服务器 counters（与侧栏同源），但**分页/刷新时机**仍会让两者
短暂错开；翻页时是一次性 `LIMIT 100` 查询 + 逐条写 FTS，慢在 SQLite 写入与 FTS 重建。

**计划**：
- 预取：列表快到底时提前拉下一页（`IntersectionObserver` + `offset`），避免点击后等待；
- 批量写入：`save_feed_entries` 已在事务里，但 FTS 逐条 DELETE/INSERT，改为一次性
  `INSERT INTO feed_entries_fts(...) SELECT ...`；
- 索引：`feed_entries(account_id, seen, published_at DESC)` 已有，补 `(account_id, feed_id, seen, published_at)`；
- 计数一致性：标记后统一走一次 counters 刷新，并在列表头显示「已加载 X / 共 Y」。

## 3. RSS 源的 favicon 显示在源列表 — todo

**现状**：`feeds` 表已存 `icon_id`（Miniflux 的图标 id），但没有抓取与渲染。

**计划**：`GET /v1/icons/{icon_id}` → PNG 字节 → 存 `feeds.icon`（BLOB，32×32）→
前端 `data:image/png;base64,…` 渲染；失败/无图标回退到通用 feed 图标；只在首次同步抓。

## 4. 分类名 / 源标题上「全部设为已读」（右键 + 长按）— partial

**已做（桌面）**：`FeedNav` 的分类行与源行右键弹出「全部标为已读 / 把整个分类标为已读」，
带数量确认，走 `PUT /v1/categories|feeds/{id}/mark-all-as-read`。

**待做（手机）**：源列表的长按菜单（当前只有左滑露出按钮）。计划在 `MobileFeeds` 的
分类/源行加 `onLongPress` 菜单，动作与桌面一致。

## 5. 手机上「邮件视图」左右滑动作可配置 — todo

**现状**：`state/settings.ts` 有 `SwipeAction`（read/archive/spam/trash/flag/snooze）与
`SwipeRow`，但设置里没有暴露「左滑/右滑」的选项界面。

**计划**：设置 → 阅读 增加两个下拉（左滑 / 右滑），可选：归档、删除、标为垃圾、收藏、
标为未读（+ 现有 snooze 保留）；写入 settings，`SwipeRow` 读同一份配置。

## 6. 文章详情收藏按钮的星标颜色 — done

已收藏 = **琥珀色（`text-amber-400`）**，未收藏 = 灰；桌面与手机一致（提交 `d067576`）。

---

## 版本

这些改动累计到 **26.12.39**（未发布）：移除列表里的「1 min」阅读时长、AI 助手入口常驻、
收藏星标变黄。其余四项（2/3/4-手机/5）尚未实现。

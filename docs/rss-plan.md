# 订阅（RSS / Miniflux）设计草案

状态：草案，待定（2026-12-04）。目标版本：26.13.x。本文只覆盖**设计**，不含实现。

## 0. 一句话

UUMail 不再自己抓 RSS：用户在「设置 → 账户」里填一个 **Miniflux** 服务地址与 API token，
客户端通过 Miniflux REST API 读文章、标已读、收藏、搜索；文章以本地 SQLite 缓存一份，
离线可读，跨设备状态由 Miniflux 统一保存。

## 1. 为什么是 Miniflux，而不是自己写抓取

| 方案 | 代价 | 结论 |
|---|---|---|
| 客户端自己抓 RSS/Atom + 解析 + 去重 + 定时轮询 | 每个平台都要后台任务；手机省电策略下不稳定；要自己实现去重、编码、图片、正文清理、OPML、全文搜索 | ✗ |
| 客户端接 **Miniflux**（聚合在服务端） | 用户需要一台 Miniflux（或已有）；客户端只做展示与状态同步 | ✓ 推荐 |
| 两者都支持 | 两套模型、两套 UI 语义 | 暂不做 |

Miniflux 已经提供：feed 抓取与去重、分类、全文搜索（Postgres FTS）、bookmark、
「全部标为已读」、OPML 导入导出、favicon、媒体代理、过滤规则。我们复用它，只做客户端。

对位参考：

- **FeedFlow**（Android 桌面全平台，开源的 Miniflux 客户端）：
  侧栏 = Timeline / Read / Bookmarks（Library）+ 分类 + 订阅源；打开原文用浏览器或内置 reader mode；
  「全部标为已读」在列表底部和菜单里；搜索带过滤 chip（Timeline / Read / Bookmarks）；
  收藏即「稍后读」，自动删除永不碰收藏；离线可存全文；滑动手势可配置。
- **Thunderbird**：把一个 feed 当成一个**文件夹**，全部文章落在本地，三栏布局，
  文件夹上直接显示未读数，右键「全部标为已读」；正文按 HTML / 简化 HTML / 纯文本切换；
  每个 feed 可设保留条数与「下载全文」。
  → 结论：**「一个 feed = 一个可标记已读的列表」是用户已经熟悉的模型**，我们照这个做。

## 2. 账号：放在「设置 → 账户」，与邮件账户并列

现在「设置 → 账户」里只有邮件账户（刚把标题从「邮箱」改成「账户」，正是为这一步）。

```
设置 → 账户
├─ 邮件账户
│   ├─ albertxu@freelamp.com   [重新同步] [删除账户]
│   └─ axu@yj777.cn            [重新同步] [删除账户]
│   ＋ 添加邮件账户
└─ 订阅服务                      ← 新增分组
    └─ Miniflux · reader.example.org   [重新同步] [删除]
        ＋ 添加订阅服务
```

添加对话框（3 个字段 + 一个高级项）：

| 字段 | 说明 |
|---|---|
| 服务器地址 | `https://reader.example.org`（只接受 `https`，本机/局域网允许 `http`，与 AI provider 同一套地址校验） |
| 认证方式 | **API token（推荐）** ← 默认；用户名 + 密码（HTTP Basic，次要） |
| API token | 掩码输入，粘贴即可；保存前用 `GET /v1/me` 验证 |
| 高级 | 同步哪些分类（默认全部）；文章缓存上限（默认 500 篇/源，见 §6.4） |

- token / 密码进**系统密钥链**（复用 `crates/uumail-core/src/secrets.rs`），不写库、不进日志、不进导出。
- 一个账号可加多个 Miniflux 实例（企业内网 + 个人各一个），但 P0 只做「多个」的**数据层**，UI 允许一个。
- 失败提示走现有命令错误通道：`401` → 「token 无效或已撤销」，连不上 → 「服务器没有响应」。

## 3. 导航与布局

### 3.1 桌面

主分区（现在：邮件 / 日历 / 联系人 / 包裹）新增 **订阅**。三栏，与外刊阅读器一致：

```
┌ 订阅 ───────────────────────────────────────────────────────────────┐
│ 未读 12   ★ 收藏 34   今天 5   全部                                 │  ← 固定视图
├──────────────┬─────────────────────────────────────┬────────────────┤
│ ▾ 科技 (8)   │ ACME 发布 Rust 1.99          09:41  │  ACME 发布 …   │
│   · Ars (3)  │ arstechnica.com                     │  ┌───────────┐ │
│   · LWN (5)  │ 今天，正文摘要两行……                │  │ 文章正文   │ │
│ ▾ 设计 (4)   │                                     │  │ （清理后） │ │
│   · Smash   │ 一篇被标为已读的文章        昨天    │  │           │ │
│ ▾ 未分类     │                                     │  └───────────┘ │
│              │                                     │ ★ 收藏  ↗ 原文 │
└──────────────┴─────────────────────────────────────┴────────────────┘
```

- 左栏：固定视图（未读 / 收藏 / 今天 / 全部）+ 分类（可折叠，带未读合计）+ 订阅源（带未读）。
  右键/长按订阅源：重命名、改分类、**全部标为已读**、刷新、删除（P2：这些都写到 Miniflux）。
- 中栏：文章列表。每行 = 来源 + 标题 + 时间 + 两行摘要 + 未读圆点；键盘 j/k、Enter 打开。
- 右栏：阅读器。顶部 = 标题、来源、时间、阅读时长；正文 = 清理后的 HTML（见 §6.2）；
  右上 = ★ 收藏 / ↗ 在浏览器打开 / 标为未读 / 上一封·下一封。

### 3.2 手机

不新增第 5 个底部 tab（现在已有 邮件/日历/联系人/设置，5 个会挤）。
放进「邮件」分区左侧抽屉里作为第二个分区入口，或底部 tab「邮件」长按切换 —— **这一点需要你定**（见 §8）。
手机上的列表沿用现有 `MobileList` 的行样式与「未读」筛选胶囊，阅读器沿用 `MobileReader` 的滚动与返回行为。

## 4. 与 Miniflux 的接口对应

所有请求带 `X-Auth-Token`（token 方式）或 Basic。

| 用途 | 请求 | 备注 |
|---|---|---|
| 验证凭据 | `GET /v1/me` | 返回 `id` / `username` / `is_admin` |
| 分类 + 计数 | `GET /v1/categories?counts=true` | `total_unread` / `feed_count` |
| 订阅源 | `GET /v1/feeds` | 含 `category`、`icon`、`parsing_error_message` |
| 未读计数 | `GET /v1/feeds/counters` | `{reads:{feedId:n}, unreads:{feedId:n}}` |
| 文章列表 | `GET /v1/entries?status=unread&order=published_at&direction=desc&limit=50&offset=0` | 可加 `feed_id` / `category_id` / `search` / `starred=true` |
| 增量 | `GET /v1/entries?order=id&direction=desc&after_entry_id=<最大 id>` 或 `changed_after=<时间戳>` | `after_entry_id` 是 id 游标，最稳 |
| 单篇全文 | `GET /v1/entries/{id}` | 列表返回的 `content` 可能被截断，打开时按需取 |
| 标已读/未读 | `PUT /v1/entries` `{"entry_ids":[..],"status":"read"}` | 204 |
| 收藏/取消 | `PUT /v1/entries/{id}/bookmark` | 204，**切换语义** |
| 整个订阅源已读 | `PUT /v1/feeds/{id}/mark-all-as-read` | 「文件夹全部已读」 |
| 整个分类已读 | `PUT /v1/categories/{id}/mark-all-as-read` | 侧栏分类上的那一项 |
| 全部已读 | `PUT /v1/users/{id}/mark-all-as-read` | 需二次确认（危险操作） |
| 刷新抓取 | `PUT /v1/feeds/refresh`（全部）/ `PUT /v1/feeds/{id}/refresh` | 服务端后台抓取，客户端只触发 |
| 服务端搜索 | `GET /v1/entries?search=<q>&limit=50` | Miniflux 用 Postgres 全文（标题+正文） |
| 订阅新源（P2） | `POST /v1/discover` → `POST /v1/feeds` | 发现 + 添加 |
| OPML（P2） | `GET /v1/export` / `POST /v1/import` | 迁移用 |

## 5. 本地数据模型（新增 migration，不动现有表）

```sql
-- 订阅服务（与邮件 accounts 完全分开：协议、同步、错误语义都不同）
CREATE TABLE feed_accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,              -- "reader.example.org"
    base_url TEXT NOT NULL,          -- https://reader.example.org
    auth TEXT NOT NULL,              -- 'token' | 'basic'
    username TEXT,                   -- basic 用；token 方式为 NULL
    secret_ref TEXT NOT NULL,        -- 密钥链里的键名，值不落库
    user_id INTEGER,                 -- Miniflux 用户 id（mark-all 用）
    sync_categories TEXT NOT NULL DEFAULT '',  -- 逗号分隔，空=全部
    last_sync_at INTEGER,
    created_at INTEGER NOT NULL
);

CREATE TABLE feed_categories (
    account_id TEXT NOT NULL REFERENCES feed_accounts(id) ON DELETE CASCADE,
    id INTEGER NOT NULL,             -- Miniflux 分类 id
    title TEXT NOT NULL,
    unread INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, id)
);

CREATE TABLE feeds (
    account_id TEXT NOT NULL REFERENCES feed_accounts(id) ON DELETE CASCADE,
    id INTEGER NOT NULL,             -- Miniflux feed id
    category_id INTEGER,
    title TEXT NOT NULL,
    site_url TEXT,
    feed_url TEXT,
    icon BLOB,                       -- 32×32 PNG，抓一次存本地
    error TEXT,                      -- parsing_error_message
    unread INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, id)
);

CREATE TABLE feed_entries (
    account_id TEXT NOT NULL REFERENCES feed_accounts(id) ON DELETE CASCADE,
    id INTEGER NOT NULL,             -- Miniflux entry id
    feed_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    author TEXT,
    published_at INTEGER NOT NULL,
    summary TEXT NOT NULL DEFAULT '',-- 纯文本，供列表与 FTS
    content_html TEXT,               -- 清理后的正文；NULL = 还没取
    reading_time INTEGER,
    starred INTEGER NOT NULL DEFAULT 0,
    seen INTEGER NOT NULL DEFAULT 0, -- read
    saved INTEGER NOT NULL DEFAULT 0,-- 本地留档（收藏即留档，见 §6.3）
    changed_at INTEGER,
    PRIMARY KEY (account_id, id)
);
CREATE INDEX feed_entries_list ON feed_entries (account_id, feed_id, published_at DESC);
CREATE INDEX feed_entries_unread ON feed_entries (account_id, seen, published_at DESC);

CREATE VIRTUAL TABLE feed_entries_fts USING fts5(
    title, summary, content, content='feed_entries', content_rowid='rowid'
);
```

- **只缓存，不权威**：`status`/`starred` 以 Miniflux 为准，本地是镜像；冲突时（同一操作两端并发）拉一次为准。
- 清理策略：超过 `cache_limit`（默认每源 500 篇）且**未收藏**的文章，删除正文，保留标题/链接一行（列表仍完整）；收藏永不删。

## 6. 行为细节

### 6.1 未读与「全部已读」

- 打开文章即 `status=read`（设置里可关，默认开；与 FeedFlow 一致）。
- 列表滚动不自动标已读（邮件习惯里没有这个，避免误解；P2 可作选项）。
- **订阅源 / 分类的「全部标为已读」**：必须（你点名要的）。菜单项 + `⌘/Ctrl+Shift+A`；确认框写清数量
  「把「科技」下的 128 篇标为已读？」，成功后本地立刻置位，再以 `GET /v1/feeds/counters` 校准。
- 已读文章默认**不**从列表消失（邮件客户端的行为），只是圆点变淡；切到「未读」视图才隐藏。

### 6.2 正文安全（重点）

RSS 正文是**别人给的 HTML**，按不可信内容对待：

- Rust 侧限定标签白名单 + 去脚本/事件/表单/iframe（复用 `uumail-core` 现有的邮件 HTML 清理），
  前端再用 DOMPurify 3.5.1（今天刚因安全公告升级）兜一层。
- 远程图片：默认不自动加载，顶部一条「显示图片」提示（与邮件阅读器完全一致，复用现有组件）；
  加载走现有图片代理（`uumailimg:`）或 Miniflux 的 media proxy。
- 链接：一律 `open_url` 外部打开并显示域名；`javascript:` / `data:` 直接拒绝。
- 附件（enclosure）：先列成可点链接，不自动下载；下载走现有附件落盘与「危险文件」询问流程。
- 不执行文章里的任何脚本、不自动提交表单、不内联 iframe。

### 6.3 收藏（你点名要的「文章链接收藏」）

- 收藏 = Miniflux 的 `bookmark`（服务端 star，跨设备一致），**同时**本地存一份正文快照
  （`saved=1`，永不被 §5 的清理策略删掉）。理由：源站删文/改文很常见，收藏若只存链接等于没存。
- 收藏夹视图 = `?starred=true`，按收藏时间倒序（用本地 `changed_at` 或 Miniflux 返回顺序）。
- 可导出：P1 提供「导出收藏为 Markdown/HTML」（一篇一个文件 + 索引），企业场景下便于归档。

### 6.4 搜索（你点名要的「标题搜索」）

两层，输入框一个，行为可预期：

1. **默认：本地 SQLite FTS5**，即时、离线可用，覆盖已缓存文章的标题 + 摘要 + 正文。
   语法前缀：`title:关键词` 只搜标题；`site:arstechnica.com` 按来源域；不带前缀 = 全部字段。
2. **「在服务器上搜索」**（一个按钮/回车长按）：`GET /v1/entries?search=`，能搜到本地没缓存的老文章；
   结果直接补进本地缓存。

搜索历史与最近搜索沿用命令面板（`⌘K`）的样式。

### 6.5 刷新与轮询

- 前台：进入「订阅」分区 → 拉 counters（便宜）+ 增量 entries；下拉刷新 = 增量 + `PUT /v1/feeds/refresh`。
- 后台：**不做**常驻轮询（手机省电）。桌面端可每 15 分钟拉一次 counters 更新徽章（P1，可关）。
- 不显示「正在抓取」进度：抓取在服务端，进度不可见也不必要；只在订阅源上显示上次抓取时间与解析错误。

## 7. 命令（Tauri）与前端形状

新增 Tauri 命令一组（都在 `apps/desktop/src-tauri/src/feed.rs`，薄封装；逻辑在 `crates/uumail-core/src/feeds/`）：

```
feed_add_account(base_url, auth, secret, username?) -> AccountView
feed_accounts() -> [AccountView]
feed_remove_account(id)
feed_resync(id)                       // 清本地缓存，重拉分类/源/计数
feed_tree(account_id) -> {categories, feeds}   // 带未读数
feed_entries(query) -> {total, entries[]}      // 视图/源/分类/搜索/游标
feed_entry(id) -> Entry                        // 按需取全文并清理
feed_mark(ids, {status?, starred?})
feed_mark_all(feed_id | category_id | all)      // 二次确认由界面做
feed_search(q, scope: local|server)
```

前端：`features/feeds/`（`FeedsShell.tsx`、`FeedList.tsx`、`EntryList.tsx`、`EntryReader.tsx`、`FeedAccountSettings.tsx`），
状态用现有 zustand + react-query 模式；未读数进 `state/accountSync`。

## 8. 需要你拍板的四件事

1. **只做 Miniflux？** 还是也要「不接服务、客户端自己抓」的本地模式（工作量约 ×2.5，且手机后台不可靠）。
2. **手机入口**：第 5 个底部 tab（邮件 / 订阅 / 日历 / 联系人 / 设置），还是塞进「邮件」的侧栏？
3. **订阅是免费功能还是企业功能**（与本地文件夹加密保险库同一档）？
4. **收藏是否默认存全文**（我建议是，给一个总容量上限，例如 200MB / 可导出），还是只存链接？

## 9. 分期

| 阶段 | 内容 | 预估 |
|---|---|---|
| **P0** | 账号配置（token）+ 验证、分类/源/未读、列表（未读/全部/收藏）、阅读器（清理 + 图片提示）、标已读/未读、**源与分类全部已读**、本地标题搜索、浏览器打开 | 3–4 天 |
| **P1** | 收藏正文快照 + 收藏夹 + 导出、服务端搜索、增量游标与缓存清理、桌面徽章、下拉刷新触发服务端抓取、手机端完整适配 | 2–3 天 |
| **P2** | 订阅新源（discover/create）、OPML 导入导出、改分类/重命名/删除、多实例切换、关键词屏蔽只读、通知 | 3–5 天 |

P0 的数据层按 P1/P2 的字段一次建好，避免二次迁移。

## 10. 与现有功能的交叉点

- **统一搜索**（`⌘K`）：邮件与文章分开命中，分组显示（「邮件」/「订阅」），不混在一起排序。
- **收藏夹**：邮件的「已标记」与文章的「收藏」是两个东西，UI 上不合并（概念不同：一封邮件 vs 一篇网页）。
- **通知**：P2 才做，且默认关；不做「新文章推送」，只做未读徽章。
- **AI**：暂不接。若要接（摘要/翻译文章），走同一套 provider 与同意机制，独立计费标签。

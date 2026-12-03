# 架构

```
┌──────────────────────────── UUMail 桌面应用 ─────────────────────────────┐
│                                                                              │
│  WebView（React 界面）                        Rust 进程（Tauri 外壳）        │
│  ┌────────────────────────────┐   commands    ┌───────────────────────────┐  │
│  │ 布局：简洁 / Pro           │ ────────────▶ │ apps/desktop/src-tauri    │  │
│  │ 邮件、撰写、设置           │ ◀──────────── │  commands.rs、events      │  │
│  │ 日历、联系人               │    events     └────────────┬──────────────┘  │
│  └────────────────────────────┘                            │                 │
│                                                            ▼                 │
│                                                      ┌───────────────────┐   │
│                                                      │ crates/uumail-core│  │
│                                                      │  accounts、sync、 │   │
│                                                      │  smtp、store、fts │   │
│                                                      └──┬──────────┬─────┘   │
└─────────────────────────────────────────────────────────┼──────────┼─────────┘
                                                          │          │
                                   操作系统钥匙串 ◀────────┘          ▼
                                   （密码、令牌）          IMAP / SMTP 或 JMAP 服务器
```

## 组件

### `crates/uumail-core`：邮件引擎

纯 Rust 库，不依赖任何 Tauri，因此可以单独测试，也可以复用（命令行工具、未来的同步服务器）。

| 模块 | 职责 |
| --- | --- |
| `autoconfig` | 根据地址查找服务器设置：Thunderbird ISPDB、域名自身的 autoconfig、RFC 6186 SRV 记录、基于 MX 的服务商查找，最后是有根据的猜测 |
| `secrets` | 通过 `keyring` 将密码和 OAuth 刷新令牌存入操作系统钥匙串 |
| `oauth` | 针对 Microsoft 和 Google 的授权码流程，结合 PKCE 与本地回环重定向 |
| `imap` | 连接（TLS / STARTTLS）、认证（LOGIN / XOAUTH2）、列出文件夹并识别特殊用途文件夹、同步、IDLE |
| `jmap` | JMAP 客户端（RFC 8620/8621）：发现、使用密码或 API 令牌登录、方法调用、Blob、EventSource 推送 |
| `jmap_sync` | 根据已保存的状态，将邮箱和邮件同步到本地存储；通过 EmailSubmission 处理关键字、移动、删除和发送 |
| `sync` | 每个账户的任务：增量头部同步（可用时使用 CONDSTORE，否则使用 UIDNEXT 加标志窗口）、正文预取、变更事件 |
| `smtp` | 通过提交端口发送（465 TLS / 587 STARTTLS），然后保存到已发送文件夹 |
| `mime` | 使用 `mail-parser` 解析，使用 `mail-builder` 构建，使用 `ammonia` 清理 HTML |
| `tnef` | winmail.dat：每次阅读邮件时，由 `crates/uumail-tnef`（原样复制自 UUMail Server）解码（参见 [winmail.dat](#winmaildat)） |
| `threading` | 会话分组（Message-ID / In-Reply-To / References，存在时使用 Gmail 会话 ID） |
| `store` | 带迁移的 SQLite（WAL），以及用于即时搜索的 FTS5 索引 |
| `contacts` | 基于 JMAP Contacts 或 CardDAV 的通讯录；收件人建议也会从已发送和已接收的邮件中学习 |
| `mail_images`、`image_size` | 邮件阅读器中的远程图片（`uumailimg:`）：公平、快速的获取，小型内存缓存，并在显示前确定其尺寸 |
| `ocr` | 邮件图片中的文字：限制、图片尺寸、将 UUMail 服务器的 `Email/imageText` 回答映射到应用的 ID，以及平台提供的 `TextRecognizer`（参见 [图片中的文字](#text-in-pictures)） |
| `birthdays` | 联系人的生日和纪念日：服务器的生日日历、其他邮箱的本地日历，以及将生日事件移入联系人 |
| `assist` | AI 助手：UUMail 服务器的助手（`server`），或从本设备调用的提供商（`provider`、`local`），以及它们共享的提示词、回答检查、垃圾邮件信号和流式解析器（参见 [AI 助手](#ai-assistant)） |

邮件服务器始终是事实来源。本地存储只是缓存，随时可以删除并重建。

### JMAP

每个账户使用 IMAP + SMTP 或 JMAP 之一。设置时会在 IMAP 设置旁边查找 JMAP（已知服务商如 Fastmail、`_jmap._tcp` SRV 记录，然后是 `https://<domain | mail host | mail.<domain> | jmap.<domain>>/.well-known/jmap`），并在服务器有应答时选择 JMAP。账户设置可以切换回 IMAP（也可以反过来），这会重建本地缓存。

- **登录：** 使用密码的 HTTP Basic 认证；如果服务器拒绝，则将同一密钥作为 [REDACTED_TOKEN] 再尝试一次（Fastmail API 令牌）。
- **地址：** 自托管服务器通常会公布一个客户端无法访问的公共主机名（反向代理、局域网）。如果公布的 API 地址无法访问，UUMail 会使用其所获得的会话 URL 的源。
- **同步：** 邮箱会成为文件夹（路径为邮箱 ID，嵌套关系来自 `parentId`）。首次同步会列出每个邮箱最新的 400 封邮件；之后的同步只获取自已保存状态以来的 `Email/changes`。最大 2 MB 的邮件会完整下载；更大的邮件则先根据其头部存储，打开时再下载。同一封邮件若存在于多个邮箱中，只显示一次（垃圾箱、垃圾邮件、收件箱、自定义、草稿、已发送、归档——以首个匹配为准）。
- **推送：** EventSource 连接会在每次状态变化时唤醒同步；若服务器不提供推送，则每分钟检查一次。在 Android 上，若服务器公布了 Web Push 密钥（`urn:ietf:params:jmap:webpush-vapid`，UUMail Server 0.14 及更高版本），则可以通过 UnifiedPush 推送（参见下文 Android 部分；`jmap_push.rs`、`engine/push_ops.rs`）。
- **发送：** 邮件按 SMTP 的方式构建后上传，导入已发送文件夹，并以明确的信封提交（因此密送可以生效）；如果提交失败，则删除已发送副本。
- **测试：** `dev/stalwart.sh` 启动带有两个用户的 Stalwart；`tests/stalwart.rs` 覆盖设置、嵌套邮箱、带附件的发送、推送、双向标志同步、回复会话和垃圾箱。
### 设置同步

UUMail 服务器为每个登录账户保存一份设置文档（`urn:uumail:jmap:settings`，参见 UUMail-Server 的 `docs/jmap-settings.md`），网页邮件端和各应用共用这一份。引擎只负责传递它（`jmap_settings.rs`，命令 `settings_sync_accounts`、`load_user_settings`、`save_user_settings`），并在推送提到 `UserSettings` 时，以及推送连接建立后，报告 `settings:changed`。其余工作都在页面中完成，由两个文件完成，这两个文件在 UUMail-Webmail 中完全相同：

- `lib/settingsSync.ts` 将设置映射到各个键（选项各占一个键，部分位于某项功能的命名空间下，例如 `mail.detectEvents` 和 `assist.refineEvents`；列表则每个条目占一个键，签名使用 `signature:<id>`），按服务器的方式检查取值，并进行合并：首次同步时，列表取两端的并集，并以服务器的选择为准；之后，除非此处的更改仍在等待发送，否则以服务器为准。
- `lib/settingsSyncQueue.ts` 会在短暂停顿后分批发送更改，并附带 `ifInState`；若收到 `stateMismatch`，则读取、合并并重新发送。离线时的更改会保存在 `localStorage` 中，并在下一次推送、重新连接或重试时发出。服务器拒绝的键会保留在本设备上。

`state/accountSync.ts` 负责选择账户（设置 → 账户 → "同步设置"；默认为第一个能够同步的账户，或关闭），将签名保存在本地数据库中，并清理传入的签名。仅限设备的设置（布局、密度、滑动操作、动效、应用锁、后台运行、更新、工作区）不会同步。`tests/uumail_server.rs` 针对本地服务器运行：

```bash
# 在 UUMail-Server 中：创建 a.test 和 mini@a.test，然后以纯 HTTP 提供服务
UUMAIL_LISTEN__PROXY=127.0.0.1:18080 … cargo run -p uumail-server -- serve
UUMAIL_TEST_SERVER=http://127.0.0.1:18080 UUMAIL_TEST_LOGIN=mini@a.test \
UUMAIL_TEST_PASSWORD=[REDACTED_PASSWORD] cargo test -p uumail-core --test integration uumail_server:: -- --test-threads=1
```

### 通讯录

通讯录取自每个邮箱自身保存它们的位置（`contacts/`、`engine/contacts_ops.rs`），与日历的方式相同：

- **UUMail 服务器：** JMAP Contacts（RFC 9610，`urn:ietf:params:jmap:contacts`，参见 UUMail-Server 的 `docs/jmap-contacts.md`），名片以 JSContact 格式存储。
- **其他带密码的邮箱：** CardDAV（RFC 6352）。其主目录的查找方式与日历相同（RFC 6764：`_carddavs._tcp`、`/.well-known/carddav`、principal、`addressbook-home-set`），或在"设置 → 邮箱"中手动输入。同样适用 `DavClient` 的规则：仅限 HTTPS，密码只发送给该邮箱自己的站点，响应有大小限制。通讯录通过一次列表请求和 `addressbook-multiget` 批量读取，vCard 则借助 `calcard` 转换为 JSContact。JSContact 中没有对应字段的内容会保留在名片中，因此此处所做的更改会保留手机写入的信息。CardDAV 无法存储默认通讯录，因此默认设置保存在本设备上（`address_book_prefs`）。
- **Microsoft 和 Google 登录：** 目前不提供。

与日历一样，CardDAV 服务器的查找需要访问邮件域名的网站，因此会等到打开通讯录或联系人编辑器时才进行（`contacts_accounts(look: false)` 只返回已知的内容）。打开邮件和输入收件人都不会触发查找。查找失败的结果会保存在数据库中（`caldav_none_at`、`carddav_none_at`）30 天，因此没有服务器的邮箱不会在每次启动后都提供日历或通讯录；在"设置"中输入的 CalDAV 或 CardDAV 地址，或改为重新查找，都会清除该记录，而那里的"检查"会重新查找。

本地没有副本。每个账户的通讯录和名片会在内存中保留五分钟，直到此处发生更改，或 JMAP 推送提到 `AddressBook` 或 `ContactCard` 为止；`contacts:changed` 会通知页面。页面会以 JSContact 形式获取每张名片，其 ID 为应用自己的格式（`account:remote`），并在 `backend/contacts.ts` 中转换为视图所需的结构，其保存方式与网页邮件端一致。保存时只发送编辑器中实际更改的部分，形成 JMAP patch：服务器通过 JMAP 直接应用；通过 CardDAV 时，引擎会将其应用到刚刚读取的名片上，并以 `If-Match` 写回。收件人建议会先列出通讯录，然后是从邮件中学到的地址。`tests/carddav_hostile.rs` 针对本地桩服务器测试了查找、读取、写入以及恶意响应的处理。

### 生日

生日遵循 UUMail-Server 的 `docs/birthdays.md`（0.18.0），外观与网页邮件端的生日功能相同（`birthdays/`、`engine/birthday_ops.rs`、`features/calendar/BirthdayImport.tsx`）。

- **UUMail 服务器：** 服务器保留一个只读日历，其中每个生日和纪念日对应一个每年重复的事件（日历上的 `uumailBirthdays`；旧服务器用 `uwuBirthdays`）。这些事件带有 `uumailBirthday`（联系人、类型、标签、年份），应用据此计算每年的年龄，并以应用的语言生成"Mia Mood (27)"这样的标题。启用 `urn:uumail:jmap:birthdays` 后，`Birthdays/scan` 会在其他日历中查找生日事件，`Birthdays/import` 则把它们移入通讯录；服务器会在同一事务中删除该事件。导入按每批 200 个分批进行。每位联系人的提醒（`uumailReminders`，旧服务器用 `uwuReminders`）由服务器以邮件形式发送，因此编辑器只为这些账户提供提醒选项。
- **其他邮箱（CardDAV）：** 应用会根据账户的名片生成一个只读日历 `account:uwu-birthdays`，且仅在其中至少有一张名片带有日期时才生成。其颜色及是否显示保存在本设备上（`calendar_prefs.color` 和 `hidden`）；其名称由应用决定。扫描时，应用自己按照服务器的规则读取 CalDAV 日历（全天事件，且为每年重复或标记为生日；最多 20,000 个事件、每次查找 1,000 个结果、每次查找 10 位联系人）。导入时先写入名片，再通过 ETag 删除事件，因此即使删除失败，事件会残留，但日期绝不会丢失。这些账户没有提醒：应用关闭时没有任何东西会发送它们。

日期来自 JSContact 的 `anniversaries`（出生和婚礼），以及 Apple 的 `X-ABDATE`；年份为 0、1604 或 `X-APPLE-OMIT-YEAR` 时表示"无年份"。2 月 29 日的生日在其他年份显示为 2 月 28 日。所有显示生日的位置都会显示年龄：日历视图中带有蛋糕图标，事件弹窗中有一个指向联系人的按钮，联系人列表和联系人页面也会显示年龄。
### 邀请

邮件中的邀请遵循网页邮件端（`features/calendar/Invitation.tsx`）以及服务器的 iTIP 代码，其中 `calendar/itip.rs` 原样复制。`calendar/invite.rs` 读取第一个 `text/calendar` 部分（最多 1 MiB，显示最多 50 位参与者），判断发件人是否有权这样做（对于请求和取消，须为组织者；对于回复，须为参与者；安全审计编号 WEBMAIL-2），并生成 iTIP REPLY 邮件。`engine/invite_ops.rs` 通过 UID 查找事件，并根据事件所在位置进行回复：

- **UUMail 服务器：** 通过 `CalendarEvent/set` 更新参与者的状态，并附带 `sendSchedulingMessages`；由服务器向组织者发送邮件。
- **Microsoft / Google：** 通过 `iCalUId` / `iCalUID` 找到事件；Graph 使用 `accept` / `tentativelyAccept` / `decline`；Google 则以 `sendUpdates=all` 修补参与者的 `responseStatus`。
- **其他情况：** 事件（组织者一方带有 `SCHEDULE-AGENT=CLIENT`）会被放入包含该事件的 CalDAV 日历，或默认日历中；或放入本设备上只读的"邀请"日历（`local_invites`，最多 2,000 个事件），然后通过 SMTP 或 JMAP 提交发出 `METHOD:REPLY` 邮件。

SEQUENCE 决定邮件是新邀请、与已有相同、更新，还是已过时；已过时的邮件无法回复。同一系列中针对某一日期的邮件会合并进已存储的系列中。取消操作会移除事件或添加 EXDATE，但仅在点击之后执行。回复邮件会被显示，但不会应用到已存储的副本上。

### `apps/desktop/src-tauri`：外壳

这一薄层负责应用的生命周期：窗口、托盘、通知、更新器，以及命令/事件桥接。每个 Tauri 命令都对应核心中的一个函数。长时间运行的任务（同步、IDLE）位于核心任务中，它们会向界面推送 `mail:changed` 和 `account:status` 等事件。

桌面端和 Android 共用此 crate；`src/lib.rs` 包含命令，而 `src/desktop.rs` / `src/android.rs`（均以 `platform` 名称引用）则包含两者的差异部分：桌面端的托盘、更新器和对话框，以及 Android 上的 Kotlin 桥接。

### Android

Android 应用与其他平台是同一个 Tauri 应用（`tauri.android.conf.json`，包名 `app.uumail`，Android 10+）。`src-tauri/gen/android` 中的 Gradle 项目已纳入版本控制，因为其中包含 UUMail 自己的 Kotlin 代码。

- **引擎的生命周期与进程一致，而非与窗口一致：** `UwuApplication.onCreate` 通过 `crates/uumail-android` 启动它，Tauri 窗口则借用它（`tauri::async_runtime::set` 接入其 Tokio 运行时）。这样，前台服务 `MailWatchService`（带有一条安静的通知）即使没有窗口，也能保持 IMAP IDLE 和 JMAP 推送的连接。当 Android 在服务运行期间销毁窗口时，下次启动会通过 `RelaunchActivity` 进入一个新进程，因为网页视图无法挂载到第二个 Activity 上。
- **桥接：** Rust 调用 `UwuBridge.call(method, json)`，Kotlin 调用 `UwuNative.call(method, json)`——两个方向各一个 JNI 函数，基于与 tao 和 wry 相同的 jni 0.21（0.22 在 Android 上的类查找失败）。Kotlin 负责 Android Keystore（密码）、带操作的通知、分享和 `mailto:` 意图、打开文件、下载、APK 安装器以及系统栏。
- **使用 Microsoft 或 Google 登录：** 浏览器通过 `app.uumail://oauth` 返回。`Launch.kt` 只将该 URL 传递给 `Engine::finish_sign_in`，后者再交给正在等待的登录流程（其中检查 state 和 PKCE）；该链接本身从不记录到日志中。
- **TLS：** IMAP、SMTP、JMAP 和 HTTPS 会根据 Mozilla 的根证书列表（`uumail_core::tls`）检查证书，因为 Android 自身的检查需要在第一次连接前加载 Java 类。用户安装到手机上的证书尚不受信任。
- **离线窗口：** 手机会完整保留最近 90 天的邮件（`Engine::set_offline_days`）；更早的邮件则只存储邮件头和预览，而 `Engine::search_server` 可以查找并添加从未下载的邮件。
- **签名：** CI 先构建未签名的 APK，然后在单独的步骤中使用 `UUMAIL_ANDROID_KEYSTORE_*` 密钥签名，并检查固定的证书，因此新版本可以覆盖安装旧版本，且在运行第三方构建代码时密钥从不存在于环境中。
- **应用锁：** 覆盖界面（锁定时对话框会关闭）；开启后，通知中不包含发件人和主题，"最近使用"中也不显示预览。
- **UnifiedPush：** 安装了分发应用（ntfy、NextPush、Sunup 等）并在"阅读"中开启该开关后，`Push.kt` 会将每个服务器公布了 Web Push 密钥的 JMAP 账户，注册为其自己的 UnifiedPush 实例。引擎会为该端点创建 JMAP `PushSubscription`（RFC 8620 §7.2），使用连接器的 Web Push 密钥（RFC 8291）以及由随机安装 ID 与账户哈希得到的 `deviceClientId`，回应服务器的 `PushVerification`，大约每天续期一次（在同步之后，以及由定期任务 `PushRenewJob` 触发），若服务器丢失了订阅或验证始终未到，则重新创建，若服务器的密钥已更改，则将其移除。连接器会解密每条推送；若一条 `StateChange` 提到该登录的账户，则会在唤醒锁下立即同步。当所有账户都以这种方式通过验证后，`MailWatchService` 及其通知会停止；IMAP 账户和其他 JMAP 服务器仍需保留它。

### `apps/desktop/src`：界面

React 19、Vite、Tailwind CSS 4、TypeScript。

- `backend/`：一个 `Backend` 接口，有两种实现：`TauriBackend`（真实引擎）和 `DemoBackend`（内存中的示例数据）。`pnpm dev` 会在普通浏览器中以示例数据运行界面，这使界面工作更快，也让截图可以复现。
- `state/`：界面状态（zustand）及持久化设置。
- `i18n/`：每种语言的英文和德文字符串，分为两个 i18next 命名空间：`neutral`（完整）和 `playful`（覆盖项）。`useT()` 会根据当前语气选择命名空间；缺少的俏皮键会回退到中性版本。
- `features/`：邮件列表、阅读器、撰写器、引导流程、设置、日历、联系人，以及 `features/dates`（邮件中的日程，参见"邮件中的日期"；查找器本身位于 `lib/dates`）。`features/mobile` 是 700 px 以下的手机布局：列表、阅读器、抽屉、滑动操作、下拉刷新、应用锁以及 Android 桥接钩子。
### 邮件渲染

邮件的 HTML 先在 Rust 中清理，然后显示在一个 `<iframe sandbox>` 中：该框架没有脚本权限，并带有阻止所有远程内容的 CSP。"加载远程图片"会为该邮件重新渲染，并允许其图片加载。"始终加载"会记住该地址或企业域名（来自公共后缀列表的可注册域名，绝不会是邮件服务商），保存在设置中，并列在 设置 → 阅读 下。

即使已被允许，网页视图也绝不会直接从发件人处加载远程图片：阅读器会将每个图片地址改写为应用的 `uumailimg:` 协议（并附带邮件所属的账户），而应用的 CSP 不允许其他远程图片。随后由 Rust 获取图片（`Engine::mail_image`）：如果账户的 UUMail 服务器提供 `urn:uumail:jmap:remote`，则通过该服务器获取（服务器可能经由 VPN 访问，参见服务器的 docs/jmap-remote.md；对于 IMAP 账户，其服务器如何被识别，参见下文"发件人图片"）；否则，若设置了隐私代理，则从本设备通过设置 → 阅读 中的隐私代理获取（`socks5://…`、`http://…`）。同一代理也用于发件人图片查询和一键退订；邮件、日历和更新从不经过它。在界面说明需要哪个代理之前，这些请求会等待，而不会在没有代理的情况下直接发出。

邮件正文会立即显示；其远程图片随后加载。阅读器文档中不包含这些图片的地址（`features/mail/remotePictures.ts`）：每个 `<img>` 最初都是一个透明的 SVG 占位符，尺寸与邮件给出的尺寸一致，并带有闪烁效果，其 `uumailimg:` 地址则另存一旁。页面随后请求这些图片的尺寸（`Backend.imageSizes`，Tauri 命令 `image_sizes` 通过 `Channel` 返回结果，邮件关闭时或 20 秒后由 `cancel_image_sizes` 停止；`Engine::image_sizes`）。若 UUMail 服务器在 `urn:uumail:jmap:remote` 中公布了 `imageSizesUrl`，则由服务器自行告知尺寸（以流式 NDJSON 返回，最多 200 个地址；对于此类服务器上的 IMAP 账户，则通过图片登录实现）。对于其他所有账户，应用会获取图片（`MailImages::probe`，每封邮件最多 100 张），并从图片头部读取每张图片的尺寸（`image_size`：PNG、GIF、JPEG、WebP、SVG 的 `width`/`height`/`viewBox`），并将图片字节保存在内存缓存中（最多 32 MB 和 2000 张图片，保留 5 分钟），之后的 `uumailimg:` 请求和深色模式都从该缓存读取。图片只有在其占位符已具有真实尺寸后才会获得真实地址，因此图片到达时页面不会发生位移；若邮件中同时给出了宽高，则会立即加载。无法获取的图片会显示为同样尺寸的安静方框；追踪像素（最大 2×2，或未给出尺寸）则保持为不可见的小点。邮件上方的细条会统计图片数量。自行获取时，应用会保持公平：连接超时 3.5 秒，每张图片 9 秒，同时最多 8 个请求，每个主机最多 3 个，因此单个慢速主机不会拖累其他请求；未响应的主机会被暂停一分钟。深色模式只会在真实图片加载完成后才对其重新着色。

### winmail.dat

Outlook 和 Exchange 有时会将邮件正文、附件和会议信息打包进一个 `application/ms-tnef` 部分（`winmail.dat`）。邮件本身保持原样；引擎在读取邮件时（适用于所有类型的账户，因为它自己解析原始邮件）会解码该部分（每封邮件最多四个，受解码器限制约束）：其中的附件会出现在列表中，顺序与原来相同，并以相应编号供打开；会议信息会以 `invite.ics` 的形式排在最前面（`text/calendar`，METHOD 为 REQUEST、CANCEL 或 REPLY，显示方式与任何邀请相同；若邮件本身已有真正的 `text/calendar` 部分，则以其为准）；HTML 中通过 `cid:` 内联显示的图片会被保留；附带的邮件则以 `.eml` 文件形式出现。当 MIME 中没有正文时，TNEF 正文会作为邮件正文使用，因此阅读器、预览和搜索都能读到它。在此功能推出之前存储的邮件会显示 TNEF 部分本身；打开它时，若服务器可以访问，则会重新读取（每次运行一次）。

Microsoft Safe Links（`*.safelinks.protection.outlook.com/?url=…`）会以其包裹的真实链接显示、打开和复制（`lib/safeLinks.ts`）；预览和搜索索引也以同样的方式读取它们。

### 邮件中的日期

阅读器会为日历提供邮件中提及的日程（`apps/desktop/src/lib/dates`、`features/dates`，从网页版 UUMail 0.18.0 移植而来）。它只对已打开的邮件运行，且该邮件不是草稿，也未被归入垃圾邮件；同时须满足：某个账户拥有日历，并且 设置 → 阅读 → "在邮件中查找日程"（`detectEvents`，默认开启，以 `mail.detectEvents` 同步）已开启。

- **规则，在本设备上运行。** 查找器读取阅读器所显示的同一份已清理标记（`readableBody`），能识别德语和英语的日期、日期范围、星期、时间和时区，并能判断邮件是引用、转发，还是仅为页脚，同时识别日期附近的标题和地点。此过程不会将任何内容发送到设备之外。邮件上方的栏目会列出找到的日程（"找到 3 个日程"，按邮件收起；列表保存在本地存储中），正文中的日期会带有点状下划线，点击、按 Enter 或空格后会弹出卡片。
- **图片中的文字。** 当邮件中包含自身的图片（内嵌或附件，远程图片则仅在该邮件获准加载后）时，同样的规则会读取图片中的文字：`backend.imageText(messageId, remote)` 会向账户的 UUMail 服务器（`Email/imageText`）或系统的文字识别功能请求文字；`unavailable` 仅表示没有图片可以找到日程。
- **AI 助手，需主动开启。** 只有当 `assistFeatures(accountId)` 为该邮件所属账户提供 `extractEvents` 时，栏目中才会显示"用 AI 检查"；`extractEvents(messageId, includeImages)` 只会在点击时调用，或者在助手的 `assistRefineEvents` 设置（`assist.refineEvents`，默认关闭）开启时对每封打开的邮件调用。其结果会与规则查找的结果合并（`lib/dates/merge.ts`）：同一个日程只显示一次，以助手给出的时间、标题和地点为准；图片只补充文字中缺少的内容。其链接只保留 `https` 的，文字长度也有限制。
- **加入日历。** "添加到日历"会打开日历自己的事件编辑器（由 `LazyCalendarDialogs` 为整个应用挂载），并预先填好标题、开始和结束时间（按本设备的时钟）、全天设置、地点，以及引用了邮件主题和发件人的备注；提供的第一个日历是该邮件所属账户的默认日历。在用户于编辑器中保存之前，不会保存任何内容。
- **安全性。** 标记是在构建框架文档时插入的，且是在清理之后插入的，而框架仍不运行任何脚本；应用通过同源文档监听点击。邮件自带的 `data-uumail-date` 属性会先被移除，因此它无法制造可点击的伪装元素。
### 草稿

撰写器会在最后一次修改后 2.5 秒保存草稿（输入时至少每 15 秒保存一次），关闭时也会保存。`Engine::save_draft` 按发送的方式构建邮件，但保留密送（Bcc）和稳定的 Message-ID，即草稿键。通过 IMAP 时，它会以 `\Draft \Seen` 标志追加到草稿文件夹，用 `UID SEARCH HEADER Message-ID` 找出所有版本，并删除除最新一个之外的全部版本；通过 JMAP 时，它会导入到草稿邮箱，并销毁具有相同 `messageId` 的较旧邮件（在客户端比较，因为服务器并不可靠地按该标头过滤）。使用该键发送时，会删除所有版本。`open_draft` 会读回已保存的邮件，包括密送和附件。除服务器副本外，撰写器还会在本地（localStorage）保留一份本地副本：从未抵达服务器的草稿会在下次启动时恢复；在手机上，打开的草稿总会以其提示栏的形式恢复。

### 撤销发送

开启撤销发送（设置 → 撰写，默认 10 秒）后，撰写器会把邮件交给 `Engine::queue_send`。它会先检查邮件能否构建，然后存入 `outbox` 表，并在时间到达时发送。发送任务通过 `claimed_at` 认领该行，而 `cancel_send` 只会取消尚未被认领的行，因此一封邮件要么被撤回，要么被发送，绝不会两者兼有。排队中的邮件在关闭 UUMail 后仍然保留，并会在下次启动时发出。结果以 `send:done` 或 `send:failed` 的形式到达；发送失败的邮件会保留为草稿，若草稿无法保存，则保留在发件箱中（见下文）。

### 定时发送

`Engine::send_later_info` 会说明某个邮箱中定时发送的邮件在哪里等待。若邮箱是 UUMail 服务器上的 JMAP 邮箱（`urn:uumail:jmap:settings`），且其提交能力中包含 `maxDelayedSend`，则返回 `server`：`send_later` 会把邮件导入已发送，并创建一个带有 `sendAt` 的 `EmailSubmission`，与网页邮件端的做法一致（`jmap_scheduled`）。服务器对提交的唯一改动是 `undoStatus: canceled`，因此更改时间或"立即发送"时，需要先取消再把同一封邮件重新提交：取消操作单独进行，并且必须得到确认（一条 `updated` 记录，或再次读取时为 `canceled`），之后才会在另一个请求中创建新的提交，因此已在途中的邮件绝不会发送两次；如果新提交的响应丢失，则会通过查找该邮件的待处理提交来确认结果。若新提交失败，邮件会被放入草稿。停止定时发送会将邮件作为草稿移入草稿文件夹；编辑则会把它读回撰写器（密送信息来自信封），并删除服务器上的副本，因为撰写器会保存自己的草稿。列表会略去一分钟内即将发送的提交：那些属于某人的撤销窗口，而非定时发送的邮件。

其他所有邮箱则使用 `local`：邮件进入 `outbox` 表，并设置 `later = 1`（`store/send_later.rs`）。一个发件箱任务（`send_later_ops`）同时负责撤销窗口和定时发送：它按挂钟时间，用一条 `UPDATE … SET claimed_at … RETURNING` 认领到期的邮件，发送之，然后休眠到下一条记录的时间，但最多 30 秒，因此电脑睡眠时错过的时间会在唤醒后不久被注意到，而关闭 UUMail 时错过的时间会在下次启动时处理。只有当邮件已发出或草稿已接收时，记录才会离开发件箱。若定时邮件确定未被服务器接收（连接、TLS、登录、问候、MAIL/RCPT/DATA，或 4xx 回复），它会以新的时间（1、2、5、10、15、30 分钟）重新排队；之后若仍无法发送，才会保存为草稿并触发 `send:failed`。若发送在邮件已交出之后中断（SMTP），或提交的响应丢失（JMAP，`Client::call_submission`），则标记为 `ErrorCode::MaybeSent`，且绝不会重试。需要用户查看的记录会标记为 `held`，不会自行发送：`failed`（草稿也无法保存，例如仍处于离线状态）和 `unsure`（可能已发出；也包括 UUMail 启动时仍处于认领状态的记录，即它停止时正在发送的那些）。它们会在定时列表中显示原因；设定新时间或"立即发送"会再次发送它们，编辑和停止也照常工作（`send:failed` 携带 `held: true`）。更改时间、立即发送、停止（草稿写入期间保持 held，之后移出）以及编辑，都只会作用于仍然存在且未在发送中的记录，因此不会重复发送。引擎在 UUMail 运行期间工作：桌面端在托盘中，Android 在前台服务中；iOS 会挂起它，因此只有在打开应用时才会发送。

草稿：安排定时发送会像发送一样删除邮件在服务器上的草稿副本，因此只保留一份，其他设备也不会再次发送；停止定时发送则会把它恢复为草稿。每次变更都会触发 `scheduled:changed`。

### 移动、垃圾邮件与屏蔽发件人

归档、移入垃圾箱、移动和标记垃圾邮件共用同一条引擎路径（`Inner::move_to`），并会返回每一封被移动的邮件及其原所在文件夹；界面上的"撤销"（提示条或 `z`）会把它们移回原处。标记为垃圾邮件或取消标记时，若服务器支持，会先设置 `$Junk` / `$NotJunk` 关键字，然后再移入垃圾邮件文件夹或收件箱。屏蔽某个 UUMail 服务器账户上的发件人，会通过 JMAP 将该地址或 `@domain` 写入服务器的列表（`SenderList/get` 和 `/set`，能力 `urn:uumail:jmap:senders`），因此即使应用已关闭，服务器也会把新邮件归入垃圾邮件。对于其他所有账户，该条目保存在本设备的 `blocked_senders` 中，来自它的新收件箱邮件会在同步期间、发出通知之前被移入垃圾邮件。屏蔽操作还会将当前打开的邮件标记为垃圾邮件。

会话会略去回收站中的邮件，但回收站本身除外：在回收站中，会话（ID 为 `trash:<thread>`）只包含被移入回收站的邮件，因此一封被删除的回复会出现在回收站中，而其所在会话的其余部分仍留在原处。

已在目标文件夹中的邮件会留在原处，因此两次移入回收站不会删除邮件。永久删除是单独的调用 `Engine::delete_forever`，它只处理位于该账户回收站中的邮件；界面会先询问确认。刚刚移入回收站的 IMAP 邮件仍带有临时 UID，此时会通过 Message-ID 在服务器上找到它。

### 取消订阅

引擎会保存邮件中的 `List-Unsubscribe` 选项。`Engine::unsubscribe` 自己发送一键 POST（`List-Unsubscribe-Post`），但只发往带有公共域名的 HTTPS 地址，并且不跟随重定向，因此标头无法将请求引向本地网络。否则，它会从电子报所发往的身份发送邮件到列表地址；作为最后手段，它会把页面地址交给应用打开。一键请求若已发出但被拒绝，会以 `OneClickFailed` 返回，附带简短原因（主机和状态码，绝不包含链接或服务器的文字）以及所采用的方式（`mail` 或 `page`）；在对话框以 `one_click: false` 再次询问之前，不会发生任何其他操作，与网页邮件端一致。
### 发件人与签名

每个邮箱都可以使用自己的地址以及身份（identities）发送邮件：JMAP 邮箱会从服务器获取其身份（`Identity/get`，每十分钟检查一次），也可以手动添加别名。引擎会拒绝一个未在该邮箱中设置的发件地址。签名按发件人地址保存在本设备上（`signatures` 表）；可以指定一个作为新邮件的默认签名，另一个作为回复的默认签名。地址为 `@domain` 的记录是本设备上该域名所有地址通用的签名，`*` 则是适用于所有域名的签名；这些签名从不通过设置同步传输（服务器只接受针对单个地址的签名）。若邮箱位于带有 `urn:uumail:jmap:signatures` 的 UUMail 服务器上，则其按域名的签名保存在服务器中（`SignatureSettings/get`/`set`，`jmap_signatures.rs`）；页面会逐字段检查服务器的回应（`backend/jmap/domainSignatures.ts`），并采用网页邮件端的规则（`lib/domainSignatures.ts`，两者字节完全一致）。某个地址发送时使用哪个签名，采用先匹配者优先的顺序（`lib/localSignatures.ts`）：该地址自己在本设备上的签名；服务器已知地址的有效签名；本设备上的域名签名；最后是本设备上适用于所有域名的签名。撰写器会用 `data-uwu-signature` 标记插入的签名块，因此切换发件人或选择其他签名时会替换它；该标记在发送前会被移除。

HTML 中的图片（来自签名或粘贴的 `data:` URL）会在 `multipart/related` 正文中转为内嵌部分，并使用 `cid:` 链接，因为许多邮件程序不显示 `data:` 图片。接收的邮件则相反：附件保留其 Content-ID，阅读器会将 `cid:` 链接转换为已缓存文件的 blob URL，而邮件框架的策略本就允许这些 URL。
### AI 助手 <a id="ai-assistant"></a>

撰写辅助（撰写、按预设改写、调整、翻译，并提供主题建议）、邮件或会话的摘要、对垃圾邮件的第二意见、从邮件中读取的日程，以及标签。在有人设置之前它保持关闭，并且除了需主动开启的自动标签外，它从不自行采取行动。

**运行位置。** 每个邮箱都从一个*范围*获得其助手：

| 范围 | 适用于 | 由谁回答 |
| --- | --- | --- |
| UUMail 账户的 ID | 其会话带有 `urn:uumail:jmap:assist` 的 JMAP 账户 | 服务器（`assist::server`）：使用登录自身的 `accountId` 调用每个 `Assist*` 方法，并通过会话的 `streamUrl`（SSE）流式返回 |
| `device` | 所有其他邮箱（IMAP、其他 JMAP 服务器） | 在本设备上设置的提供商（`assist::local` + `assist::provider`），由 Rust 直接调用 |

页面只能看到范围（`assist_scopes`）以及每个邮箱的功能（`assist_features {accountId}`，为 null 时隐藏所有功能）。两种范围都以服务器的 JMAP 格式回答，并使用应用自己的邮件 ID；页面在 `src/backend/assistConvert.ts` 中对其进行规范化。流式返回的片段通过 Tauri Channel 传到页面；`assist_cancel` 可停止请求。

**本地提供商。** OpenAI、Anthropic（仅限 API 密钥）、Gemini、Mistral、OpenRouter，以及兼容 OpenAI 的服务器（含本机运行的本地推理服务）。设备上不支持 ChatGPT 登录。密钥保存在操作系统钥匙串中（`assist-provider:<id>`）；页面只能获得 `hasKey` 以及最后四个字符。提供商地址必须使用 `https`，但对于回环地址或私有地址上的推理服务，允许使用 `http`；地址中不得包含登录信息、查询参数或片段，且不跟随重定向。"测试"会列出提供商的模型。

**限制。** 60 秒内无任何数据，每个回答最多 180 秒（获取模型列表为 20 秒）；每个回答的正文上限为 1 MiB，每个流上限为 4 MiB，文本上限为 200 000 个字符。邮件以引用数据的形式发给模型，截断至 20 000 个字符（标签为 4 000 个字符），最多包含 20 个链接。设备上最多 10 个提供商、30 个标签。所有截断都以字符为单位，绝不会切断一个字符的中间。

**提示注入防护。** 与服务器相同的规则：提示词来自服务器，邮件作为数据置于邮件无法闭合的标签之间，JSON 回答会按其 schema 检查，标签只能是用户自己的标签之一，生成的文字只是预览，直到用户点击"插入"或"替换"。助手从不发送任何内容。

**垃圾邮件检查。** 先看事实，与 UUMail Server 0.22 一致（`assist/spam.rs` 是其 `uumail-assist` 模块的副本）。事实来自本地信号：接收服务器写入的 `Authentication-Results` 和 `X-Spam-Status`——仅限其接收边界线以上的标头（即来自其他主机的第一个 `Received`；本地跳转仅按该服务器写入的 IP 地址判断，从不依据 HELO，不计入在内），或者在 Gmail 上，紧接在该边界线之下、且其 authserv-id 属于该行主机的 `Authentication-Results`。结果按 RFC 8601 的方式读取（注释与引号字符串），只有 DMARC 通过，或在没有 DMARC 策略时其自身域名的 DKIM 或 SPF 通过，才认为 From 已通过认证（`spam::authentic`，与服务器一致）。低于此标准的结果可能出自发件人之手，不计入任何结果，包括发往 UUMail 服务器、用于其他账户邮件的内容也一样。包含未闭合注释或引号、或多余 `)` 的结果标头完全不予采信（提供商可能把发件人的文字回显其中；这也涵盖 C6-2）；同一方法若出现两次，则保留较差的结果。只有在 From 已通过认证时，发件人历史才会完整计入；DMARC 失败或结果使 From 未对齐时则完全不计；邮件若不带任何结果，则按半权计入（总计最多 1.5）；付款和紧迫性提示仍然保留，除非已知发件人同样已通过认证（服务器的 M-1）。接着计算该发件人此前来信次数，以及有多少最终进入垃圾邮件，是否在通讯录中，并执行 `phishing/` 的确定性钓鱼检查（它是 UUMail Server 版本的副本：对照品牌列表及本设备通讯录中的域名进行仿冒、同形字和 punycode 域名检测；显示名称显示了另一个地址或域名；链接文字指向与链接不同的站点；索要凭据）。`spam::assess` 将这些项目加权为一个分数和一个等级（从干净到垃圾邮件），该等级只允许部分结论；schema 中的结论枚举只包含这些结论。模型以带理由的 `{text, evidence}` 形式回答，`settle` 会将超出等级范围的结论移到该等级的默认值（`modelVerdict` 保留模型原本的结论；在设备上，"可疑"始终被允许），事实行与邮件一样进行标签转义；`verify` 会丢弃那些引用内容不在邮件中、未引用任何所列事实，或声称邮件中并不存在的链接或附件的理由（`reasonDetails`、`droppedReasons`）。回答中以 `facts` 携带评估结果。对于 UUMail 账户，所有这些都由服务器完成；较旧的服务器回答中不含 `facts`，此时卡片沿用旧的显示方式。schema 中的属性按 `required` 的顺序输出，因为提供商会让模型按此顺序生成它们。

#### 已知局限（安全审查）

0.22 版审查中的低危发现，已记录但未修复：

- 接收方被清空的 `Authentication-Results` 会被跳过，因此在接收方有多个自身结果标头的异常布局中，发件人可以选择其中哪一个生效（C6-1）。
- 每次设备上的垃圾邮件检查都会先下载完整的原始邮件，而不先做大小检查；25 MiB 的上限只在解析时生效（`engine/assist_ops.rs`，`read_for_spam_check`）。
- `sender_history` 跨所有账户统计，因此账户 A 的历史会计入账户 B（`store/assist.rs`）。
- `Device::effective` 会回退到第一个可用的提供商，因此仅为撰写设置的提供商也会用于垃圾邮件检查和标签，除非为每个功能单独选择了其他提供商（信息项）。
- 被手动从某个标签中移除的发件人，会在该 From 地址上屏蔽该标签，无论发件人是否通过认证；它只能抑制标签，不能添加标签。
- `Store::delete_account` 不是一个事务，因此中途失败可能使标签数据只被删除一半。
- `learn_by_hand` 会把未设置的 `nonAiLabels` 视为开启，把 `auto_label` 视为关闭。
- 当同一地址存在于两个账户中时，撰写器可能选中另一个账户的服务器签名（`localSignatures.ts`、`signatures.ts`）。
- 两个日期标题的正则表达式（`lib/dates/detect.ts`）在没有空格的长串上是二次复杂度：打开一封精心构造的邮件时最多约需 1 秒。
- 删除某个域名上的最后一个账户后，该域名的 `@domain` 或 `*` 设备签名仍会保留（信息项）。

**标签。** 标签是邮件上的一个关键字（`messages.keywords`），通过 JMAP 的 `Email/set` 或 IMAP 的 `STORE +FLAGS` 设置，后者仅在文件夹的 `PERMANENTFLAGS` 包含 `\*` 时可用。自动标签（设备范围，需主动开启）会在同步后检查新的收件箱邮件：每次最多 20 封，每天最多 200 封，每封的理由都会记录在标签日志中，并可在那里撤销。邮件从不会被移动或删除。判定由 `crates/uumail-labels` 完成，它是 UUMail Server 版本的逐字节一致副本，因此设备和服务器的标签结果相同（参见其 docs/labels.md）：八个基础标签（德文/英文名称、固定定义、`auto` 开关、同名标签会被采用，已删除的标签可用 `{"base": …}` 恢复），然后对每封邮件依次应用该标签的规则、其检测器或其基础标签的检测器、已学习的发件人、分类器以及相似邮件（按词语匹配）；模型只用于这些步骤后仍无法确定的标签，它会读取邮件中的事实、提示和用户的更正（`label_shots`）；"不确定"视为否，事实可以排除一个"是"，模型对超过两个标签说"是"的结果不予采信，且每封邮件最多获得一个主标签（0.8）和一个次标签（0.88）。用户手动从某个发件人的邮件中移除的标签会保持移除状态（计数 −1）。若服务器负责设备的 AI，则 `AssistLabel/suggest` 会针对存疑的标签给出回答，并适用同样的规则。`assist_check_overlap` 会提示标签之间的重叠（服务器的 `AssistLabel/checkOverlap`，或设备上该 crate 的检查）。

**日程。** `assist_extract_events {messageId, includeImages}` 会请求该邮箱的助手查找日程。当 `includeImages` 为真时，UUMail 服务器会自行读取图片；在设备上，则由 `Engine::image_text` 提供邮件中内嵌和附加图片的文字（从不包括远程图片，参见[图片中的文字](#text-in-pictures)），最多 8 000 个字符，并与邮件一样作为数据处理。
## 数据位置

| 数据 | 存放位置 |
| --- | --- |
| 邮件缓存、通讯录 | `<app data>/uumail.db` |
| 已打开的附件（上限 1 GB，超出则修剪） | `<app data>/attachments/<message id>/` |
| 没有 UUMail 服务器时的发件人图片（每个域名保存 30 天） | `<app data>/pictures/<domain>.<logo\|icon>.<ext>` |
| 密码、OAuth 刷新令牌 | 操作系统钥匙串，服务名 `UUMail` |
| AI 提供商、设置、标签、标签日志、用量（设备范围） | `<app data>/uumail.db`（`assist_*` 表） |
| AI 提供商密钥（设备范围） | 操作系统钥匙串，服务名 `UUMail`，条目 `assist-provider:<id>` |
| 界面设置 | WebView 本地存储（`uumail.settings`） |
| 已收起日程栏的邮件（最新 500 封） | WebView 本地存储（`uumail.datesDismissed`） |

`<app data>` 在 Windows 上为 `%APPDATA%\app.uumail.desktop`，在 macOS 上为 `~/Library/Application Support/app.uumail.desktop`，在 Linux 上为 `~/.local/share/app.uumail.desktop`（由 Tauri 标识符决定）。在 Android 上，它是 `app.uumail` 的应用私有数据文件夹；密码使用保存在 Android Keystore 中的密钥加密，并存放在应用的私有偏好设置中。

## 发件人图片

对于企业地址，引擎按以下顺序查找图片：BIMI 标志（`default._bimi.<domain>` TXT 记录，通过 HTTPS 获取 SVG），然后是网站链接的应用图标或最大的图标，最后是 `/favicon.ico`。它只会联系可注册域名（`news.mail.shop.example` → `shop.example`），通过 HTTPS 进行，不带 Cookie 或 Referrer，同时最多处理四个域名，并将结果（包括"未找到"）记住 30 天。邮件服务商的地址（Gmail、GMX、Outlook 等）以及没有公共后缀的名称永远不会引发请求；指向 IP 地址、`localhost` 或本地名称的图标链接或重定向会被忽略。该设置位于"阅读"下，默认开启。

如果邮箱中包含 UUMail 服务器上的账户，则由该服务器查找图片（`/jmap/picture`），无论邮件到达哪个邮箱，公司都不会看到本设备的请求。否则，若设置了隐私代理，查找会通过该代理进行；BIMI 记录则直接向 DNS 查询。

图片按地址（小写）逐个请求，与网页邮件端相同。头像会先使用已加载联系人的自有照片（`data:` 图片）；不会仅为头像而加载通讯录。随后引擎的处理方式如下：若有 UUMail 服务器，则逐个地址向服务器询问，服务器会先返回联系人照片或本人图片，然后才是公司标志（`X-Picture-Kind: photo|logo|icon`）；这些回答在内存中保留六小时（最多 2,000 个地址，最多 32 MB；若服务器未响应，则保留五分钟，期间以已缓存的公司标志代替）。设置关闭时，引擎以 `local=1` 发出请求（不会请求任何需要其他服务器的内容，此时只使用缓存），头像仅显示个人图片。联系人变更后，超出引擎内存范围的每个头像都会重新请求。超过 2 MB 的图片，或其文件头声明超过 4096 × 4096 像素的图片，会在解码前被拒绝。SVG（BIMI 标志始终为 SVG）只以 `data:` URL 的形式传给页面，绝不会作为应用自身源的资源 URL 出现（审计项 W-35）；缓存的位图则通过资源协议加载。通讯录编辑器中的标志按钮会以 `source=logo` 请求。

这也包括 UUMail 服务器上的 IMAP 账户。当 IMAP 连接建立时，服务器会声明自己的身份（`UUMail IMAP ready`），此时引擎才会另外通过 JMAP 登录，使用账户的 JMAP 地址或 `https://<imap host>/.well-known/jmap`，仅为获取其图片。这一登录与 JMAP 账户的连接相互独立，因此不会有其他功能将该账户视为 JMAP 账户；若登录失败，则在应用运行期间不再重试；其他服务商永远不会收到 JMAP 登录请求。

## UUMail 邮箱的服务器功能

遮蔽地址（`https://www.fastmail.com/dev/maskedemail`）、本人头像（`urn:uumail:jmap:profile`）以及共享日历（`urn:ietf:params:jmap:principals`，JMAP 日历上的 `shareWith`）都在邮箱的 JMAP 会话中被发现，方式与助手和域名签名相同。引擎使用其持有的登录信息调用它们（`jmap_masked.rs`、`jmap_profile.rs`、`calendar/jmap_cal.rs`、`engine/account_ops.rs`）；页面只获得结果。页面发送的每个字段都会先按服务器的限制检查，每个回答也都会逐字段、按边界读取（名称会去除控制字符和双向字符）。头像图片以页面裁剪后的 `data:` URI 传给引擎，其类型根据字节内容判断（JPEG、PNG、WebP、GIF，绝不接受 SVG），且只返回图片。"设置 → 头像"和"遮蔽地址"只会在服务器提供这些功能的邮箱中显示（`server_account_features`，每个服务器 4 秒），若有多个邮箱，则可以选择邮箱。离开他人共享的日历相当于对其执行 `Calendar/set destroy`；所有者仍会保留该日历。

## 联系人照片

编辑器会将每张图片裁剪为正方形 JPEG（`lib/pictures.ts`，与网页邮件端一致），并将其放入名片的 JSContact `media` 中。UUMail 服务器将其保存在名片中；CardDAV 则将其保存为 vCard 的 `PHOTO`。Microsoft Graph 和 Google People 则将照片与联系人分开保存：这些名片带有标记 `uwuRemotePhoto`，引擎会把照片从补丁中取出，并通过 `PUT/DELETE contacts/{id}/photo/$value` 或 `updateContactPhoto`/`deleteContactPhoto` 写入（`engine/photo_ops.rs`）；照片只有在打开联系人时才会获取（`contact_photo`，绝不会为整个列表获取）。Google 照片链接在不登录、不跟随重定向的情况下获取，上限 8 MB，且只允许来自 `*.googleusercontent.com` 的链接。

"拍照"通过文件输入框调用系统相机（`accept="image/*" capture="user"`，仅限手机），而不使用 `getUserMedia`：网页视图无需相机权限，也无需构建实时预览。在 Android 上，wry 的文件选择器会把应用外部 `Pictures/` 文件夹下的一个文件交给相机应用（`file_paths.xml`），而相机应用无需 UUMail 授予 CAMERA 权限，因为 UUMail 并未声明该权限。在 iOS 上，网页视图的选择器提供"拍照"，并通过 `NSCameraUsageDescription`（`Info.ios.plist`）请求权限。桌面端则提供"选择"、拖放和粘贴。公司标志按钮会获取联系人地址对应的应用发件人图片。
## 图片中的文字

有些邮件中真正重要的信息只以图片形式存在：海报、邀请函，或印有日期的传单。`Engine::image_text`（命令 `image_text`）会读取邮件图片中的文字，以便像在正文中一样从中查找日期。

- **UUMail 账户**（带有 `urn:uumail:jmap:imagetext` 的 JMAP 会话）会向其服务器请求（`Email/imageText`，参见 UUMail-Server 的 `docs/jmap-image-text.md`），由服务器使用 Tesseract 读取图片。同一请求还会通过 `Email/get` 获取邮件的附件，因此服务器的 blob ID 会映射为应用中的附件 ID（先按 Content-ID 匹配，再按名称和大小，最后按位置）。若服务器的 OCR 已关闭（`unavailable`），图片则交由本设备处理。
- **其他所有邮箱**（IMAP、其他 JMAP 服务器）由本设备读取，其图片不会因此离开设备。引擎从附件缓存或邮件本身获取内嵌（`cid:`）以及附加的 PNG、JPEG、GIF 和 WebP 图片（所有图片只下载一次），远程图片则仅在阅读器允许该邮件加载它们时才获取，获取方式与阅读器相同，即通过 `Engine::mail_image`（UUMail 服务器或隐私代理）。服务器的限制同样适用：每封邮件最多 20 张图片，边长不足 64 像素的（图标、间隔图、追踪像素）不处理，超过 10 MB 或 4000 万像素的不处理，每张图片最多 20 秒，每封邮件最多处理 90 张，在本设备上同时处理两张。其余图片计入 `skipped`。结果会保存在内存中，保留最近 64 封邮件的结果，但若某张图片未能获取或读取，则不予保存。

识别器会在应用启动时通过 `EngineOptions::recognizer` 交给引擎：

| 平台 | 识别器 | 说明 |
| --- | --- | --- |
| macOS、iOS | Vision `VNRecognizeTextRequest`（`crates/uumail-ocr`，objc2） | 使用精确级别并进行语言校正；在 macOS 13 及以上检测语言（iOS 始终检测，需要 17 及以上）；macOS 11–12 使用固定的拉丁语系语言列表。iOS 通过 `tauri.ios.conf.json` 链接 `Vision`。 |
| Windows | `Windows.Media.Ocr`（`crates/uumail-ocr`，`windows` crate） | 使用用户语言中第一个已安装识别器的语言；若都没有，则返回 `unavailable`。超过 `OcrEngine::MaxImageDimension` 的图片会先缩小。 |
| Android | Google Play 服务中的 ML Kit 拉丁文字识别（`PictureText.kt`，通过 `UwuBridge`） | 使用未打包的 `play-services-mlkit-text-recognition`：识别模型随 Play 服务提供，因此 APK 只增加几百 KB，而打包版本每个 ABI 需要数 MB。没有 Play 服务时，此功能为 `unavailable`。图片以文件形式通过桥接传递，存放在应用缓存中，用完即删。 |
| Linux | 无 | 返回 `unavailable`：该功能保持静默关闭。 |

## 登录验证码

UUMail 服务器会在收到的邮件中查找登录验证码和链接（`urn:uumail:jmap:verification`，参见 UUMail-Server 的 `docs/jmap-verification.md`）；应用自身从不查找它们。其他服务器和 IMAP 都不提供此功能。

- **请求：** 仅当会话公布了该能力时才会请求（之后它会加入每个请求的 `using`）。在一次带来或更改了邮件的同步之后、首次同步之后，以及最早的验证码即将过期时，`jmap_verification::fetch` 会在一个请求中发送 `VerificationCode/query`（`{expired: false}`），并附带 `Email/get` 获取 `verification` 属性。本设备会再次检查每个字段（来源为主机名、验证码为 4–16 位字母、数字或连字符、链接为来源或其子路径下的 `https`、过期时间不超过邮件到达后一天、`autofill` 仅用于 `source: header`）。本设备没有的邮件所对应的验证码会被忽略。`engine/verification_ops.rs` 只将它们保存在**内存中**，绝不写入磁盘；`Engine::verification_codes`（命令 `verification_codes`）会按从新到旧的顺序给出有效的验证码。
- **推送：** 当服务器具备该能力时，Web Push 订阅会在 `types` 中包含 `VerificationCode`（已有的订阅会在下次续期时获得）；推送来的验证码本身不被信任，它只会触发该账户的一次同步。
- **界面：** `useVerificationCodes`（react-query）会在 `mail:changed`、`mail:received`、`accounts:changed` 以及最早的验证码即将过期时重新获取；验证码栏、列表行上的标签和阅读器提示会自行倒计时。开发版中的 `?demoCodes` 仍会用虚构的验证码展示设计效果。
- **通知：** 带有验证码的新邮件会以验证码的形式发出通知（`notify::code_notification`）：标题为"来自 {sender} 的登录验证码"，正文为"482 913 · 来源"。关闭"显示发件人和主题"时，它只是普通的隐藏邮件通知。锁屏只显示来源，除非开启了"在锁屏上显示验证码"（默认关闭）。

| 平台 | 通知的行为 |
| --- | --- |
| Android | 独立通知，首个按钮为"复制验证码"，其后是"标为已读"和"归档"。复制操作交给 `NotificationActionReceiver`，它会将验证码放入剪贴板并标记为敏感（`EXTRA_IS_SENSITIVE`），无需打开 UUMail；公开（锁屏）版本只显示来源，除非设置允许显示验证码。通知 15 分钟后消失。文字来自窗口的设置，保存在引擎进程中（`uumail_android::set_notify_prefs`）；若进程由推送在任何窗口打开之前启动，则使用英文默认值，并且绝不会在锁屏上显示验证码。 |
| macOS、Windows、Linux | 没有按钮：桌面端的 `tauri-plugin-notification` 不支持操作。通知始终显示锁屏文字（默认只显示来源，开启设置后显示完整验证码）；点击即打开 UUMail，在那里验证码栏可将其复制。 |
| iOS | 同样没有按钮：通知插件尚未接入操作类别。文字与桌面端相同；点击即打开 UUMail。 |

**自动填充**（`autofill: true`）目前在任何地方都未提供：应用没有自动填充机制（没有 Android `AutofillService`，也没有 iOS 的一次性验证码提供者），因此该标志只是被保留下来。

## 安装程序与更新

`apps/setup` 是 UUMail 自己的安装程序，是同一种带有小悠 (SiaoU) 的小型 Tauri 应用，适用于 Windows、macOS 和 Linux。它内含 UUMail（在构建时由 `pnpm build:setup` 进行 zstd 压缩打包，用户端的说明参见 [install.md](install.md)），并为当前用户安装，无需管理员权限。`--silent` 参数可在没有窗口的情况下执行同样的操作，CI 正是用它来测试安装程序。
### Windows

载荷为 UUMail 可执行文件。有两个版本：x64 和 ARM64（`aarch64-pc-windows-msvc`，在 GitHub 的 `windows-11-arm` 运行器上原生构建）；两者安装到同一位置，因此互相替换。更新所用的密钥在构建 UUMail 时即已固定：在 ARM 电脑上（模拟运行）的 x64 版 UUMail 仍会请求 `windows-x86_64`。WebView2 引导程序会自行为系统选择运行时，ARM64 进程与 x64 进程一样，能在 `WOW6432Node` 下找到 WebView2 的注册表项。

| 内容 | 位置 |
| --- | --- |
| 应用与 `uninstall.exe` | `%LOCALAPPDATA%\Programs\UUMail`（可更改） |
| 快捷方式 | 开始菜单（始终创建，通知所需的 AppUserModelID 也依赖于此）、桌面（可选） |
| "已安装的应用"条目 | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\UUMail` |
| 随 Windows 启动 | `HKCU\…\Run` → `UUMail.exe --autostart`（在托盘中隐藏启动） |
| 默认邮件应用 | `HKCU\Software\Classes\UUMail.mailto`、`Software\UUMail\Capabilities`、`RegisteredApplications`，然后是 Windows 的默认应用页面 |
| 记住的选项 | `HKCU\Software\UUMail\Setup` |

安装程序会替换 0.1.0 版本的旧 NSIS 安装，并保留邮件数据。卸载程序从临时副本运行，以便能删除自身；仅在用户要求时才删除邮件数据和钥匙串条目。若没有 WebView2，它会先提议下载。`UUMAIL_SETUP_SANDBOX=<folder>` 可在测试时将文件、快捷方式和注册表项重定向到指定位置。

### macOS

一个通用版本同时适用于 Apple 芯片和 Intel（`universal-apple-darwin`：Tauri 分别构建两者，再用 `lipo` 合并），应用与安装程序都是如此。载荷为 `UUMail.app` 的 tar 包；下载文件是一个包含 `UUMail Setup.app` 的 `.dmg`。两个 bundle 都采用 ad hoc 方式签名（`codesign --sign -`）：没有 Apple 开发者 ID，而 Apple 芯片会拒绝运行未签名的代码。

| 内容 | 位置 |
| --- | --- |
| 应用 | `~/Applications/UUMail.app` |
| 开机启动 | LaunchAgent `~/Library/LaunchAgents/app.uumail.autostart.plist` → `… --autostart` |
| `mailto:` | UUMail 的 Info.plist（`Info.macos.plist`）中的 `CFBundleURLTypes`；安装程序向 Launch Services 注册应用，并调用 `LSSetDefaultHandlerForURLScheme` |
| 记住的选项 | `~/Library/Application Support/app.uumail.setup/setup.json` |

这里使用 LaunchAgent 而不是 `SMAppService`：安装程序需要为另一个应用开启自动启动，而 `SMAppService` 只允许应用为自身注册，并且要求应用经过正式签名。macOS 可能会忽略或确认默认处理程序的请求；安装程序不会强求。UUMail 以"打开 URL"事件（`RunEvent::Opened`）接收 `mailto:` 链接，而不是通过命令行参数。

### Linux

新安装来自 Tauri 自带的 `.deb` 和 `.rpm`（x86_64 与 arm64，软件包名 `uumail`，安装到系统的 `/usr`）、AUR 软件包 `uumail-bin`（使用 `.deb` 中的文件，位于 `packaging/aur/`，由 `scripts/aur.mjs` 生成），或便携文件夹（解压后的 AppImage 加一个小启动器）。下面的安装程序不再作为下载提供；但它仍会为 x86_64 构建，并以 `UUMail-update-linux-x64.AppImage` 的名称发布，因为它此前安装的副本仍通过它进行更新。

安装程序的载荷是 UUMail 的 Tauri AppImage，在构建时解包，并打包为 tar：安装后的应用通过自身的 `AppRun` 运行，无需 FUSE，启动也更快。

| 内容 | 位置 |
| --- | --- |
| 应用 | `~/.local/share/uumail/app`（该文件夹为私有，权限 `0700`） |
| 菜单项与图标 | `~/.local/share/applications/uumail.desktop`，`~/.local/share/icons/hicolor/*/apps/uumail.png` |
| 命令 | `~/.local/bin/uumail`，一个指向 `AppRun` 的两行启动器（仅当该名称尚未被其他程序占用时创建；若改用链接，`AppRun` 会在 `~/.local/bin` 中查找其库文件） |
| 登录时启动 | `~/.config/autostart/uumail.desktop` → `… --autostart` |
| `mailto:` | 菜单项中的 `MimeType=x-scheme-handler/mailto`，`~/.config/mimeapps.list` 中的默认设置，以及 `xdg-mime default` |
| 记住的选项 | `~/.local/share/uumail/setup.json` |

安装程序启动的所有进程都使用干净的环境，不包含 AppImage 启动脚本设置的变量，因此 UUMail 绝不会去安装程序（此时已不存在）的 AppImage 中查找库文件，反之亦然。

### macOS 与 Linux 的安装方式

应用会先被解压到其目标位置旁边（`.UUMail.app.new-<pid>`），经过检查后再重命名到位；旧版本会先被移到一旁，只有在新版本就位后才会删除。tar 包无法设置 setuid 位，也无法使任何内容对其他用户可写，更无法写入其所在文件夹之外。卸载可在安装程序的页面中进行（"选项"下的"卸载 UUMail"）；要删除的文件夹绝不来自命令行参数。
### 更新

应用在启动后 20 秒以及此后每六小时，会检查本仓库 `updates` 分支上的 `stable.json` 或 `beta.json`（`tauri-plugin-updater`，签名会对照 `tauri.conf.json` 中的公钥进行验证）；但如果"关于"下的"自动检查更新"已关闭，则只有点击按钮时才会检查。检查循环会等待界面明确其设置后再开始，因此已保存的"关闭"设置从启动起就会生效。Android 使用其 APK 订阅源执行同样的操作。每个订阅源为每种系统提供一个条目，采用 Tauri 的平台键名。插件会先查找 `<os>-<arch>-<bundle>`，再查找 `<os>-<arch>`，其中安装包类型在 Tauri 打包时写入程序：由 `.deb` 安装的 UUMail 会找到 `linux-x86_64-deb`，而安装程序安装的解包 AppImage 则找到 `linux-x86_64`。

| 键名 | 发布文件 | 签名中的名称 |
| --- | --- | --- |
| `windows-x86_64` | `UUMail-windows-x64-setup.exe` | `UUMail-Setup-<version>.exe` |
| `windows-aarch64` | `UUMail-windows-arm64-setup.exe` | `UUMail-Setup-<version>-arm64.exe` |
| `darwin-aarch64` | `UUMail-update-macos-universal` | `UUMail-Update-<version>-macos-apple-silicon` |
| `darwin-x86_64` | `UUMail-update-macos-universal` | `UUMail-Update-<version>-macos-intel` |
| `linux-x86_64` | `UUMail-update-linux-x64.AppImage` | `UUMail-Setup-<version>-x86_64.AppImage` |
| `linux-{x86_64,aarch64}-deb` | `UUMail-linux-{x64,arm64}.deb` | `UUMail-<version>-linux-{x86_64,aarch64}.deb` |
| `linux-{x86_64,aarch64}-rpm` | `UUMail-linux-{x64,arm64}.rpm` | `UUMail-<version>-linux-{x86_64,aarch64}.rpm` |

发布文件名不含版本号，因此网站始终可以链接到最新版本。不过，UUMail 只接受这样的更新：其签名的可信注释中写明的带版本号文件名，与订阅源所宣布的版本一致（即 `updates.rs` 中的 `release_file_name`）。订阅源中的版本号并未签名；若没有这一检查，被篡改的订阅源就可能把一个较旧但签名有效的更新伪装成较新的版本。签名覆盖的是文件字节和该注释，而不包括下载地址，因此发布任务会以带版本号的名称签名一份副本，并以稳定名称发布相同的字节（`scripts/release-feeds.mjs`）。安装程序的带版本号名称是所有已发布 UUMail 版本所期望的，且永不改变。

在 macOS 上，下载的文件是 `UUMail Setup.app` 内部的安装程序本身，单独存在（并单独做 ad hoc 签名）：这是一个签名完整覆盖的文件，验证前无需解压。它在其 bundle 之外也能正常运行。它是通用版本，因此两个 Mac 键指向同一文件，并分别以两个名称各签名一次。

应用会将下载的文件保存到本地数据文件夹（`…/updates`，在 macOS 和 Linux 上仅限用户本人访问，文件只有用户可执行），显示小悠的提示，然后可以立即重启并安装，也可以等到下次启动时安装（`--update --relaunch --wait-pid`）。在安装程序运行之前，会再次检查其签名；在更新模式下，安装程序会拒绝替换较新的已安装版本，因为订阅源中的版本号未经签名。在 Linux 上，安装程序 AppImage 会将自身解压到该私有文件夹中（`APPIMAGE_EXTRACT_AND_RUN`、`TMPDIR`），而不是通过 FUSE 挂载。在 macOS 和 Linux 上，只有从安装程序所安装位置运行的 UUMail 才会通过安装程序自我更新。

从 `.deb` 或 `.rpm` 安装的 UUMail 则改为通过其软件包更新，但前提是 dpkg（`/var/lib/dpkg/info/uumail.list` 中列出了该程序）或 rpm（`rpm -qf` 显示为 `uumail`）确实安装了它：AUR 软件包携带的是 `.deb` 中的程序，其内部标识为 "deb"，并由 pacman 保持更新。软件包会在私有更新文件夹中等待，直到用户点击"立即重启"；此时会再次检查签名，然后运行 `pkexec dpkg -i` 或 `pkexec rpm -U --oldpackage`（rpm 会把 `0.3.0-beta.2` 排在 `0.3.0` 之后，否则会拒绝安装正式版），随后重启 UUMail。插件自身的软件包安装不被使用：它只对刚下载的更新有效，而对重启前已等待的更新无效。

## 安全

威胁模型与可接受的风险，参见 [SECURITY.md](../SECURITY.md) 与安全审查目录 [docs/security-audit/](security-audit/)；报告问题的方式，参见 [SECURITY.md](../SECURITY.md)。简而言之：邮件内容绝不会在应用页面中运行；文件访问、危险文件警告以及保存位置均由 Rust 决定，而非页面；链接仅对 `https`、`http` 和 `mailto` 打开，并且当链接文字所显示的站点与实际目标不同时会发出警告。AI 助手的密钥保留在钥匙串中，绝不会传到页面或日志；它发送和接受的内容，列在 [AI 助手](#ai-assistant) 下。

## 构建与发布

- 每次推送：类型检查、代码检查、单元测试、`cargo clippy`、`cargo test`（包括针对 GreenMail 和 Stalwart 的集成测试）、`cargo audit` 和 `pnpm audit --prod`。所有操作都固定到提交 SHA。
- 每次推送到 `main`：Windows 安装程序作为工作流产物；通用 macOS 安装程序（在 `macos-15` 上构建，并在那里以及 `macos-15-intel` 上，于一次性主目录中完成安装、启动、更新和卸载测试）；Linux x64 和 arm64 的 `.deb`、`.rpm` 和便携文件夹（`.deb` 会被安装和启动，便携文件夹会被启动，测试分别在两种处理器的 Ubuntu 22.04 和 24.04 上进行），以及 x64 安装程序 AppImage，它与 Mac 安装程序接受同样的测试（`.github/workflows/desktop.yml`）；经过模拟器测试的已签名 Android APK；以及经过模拟器测试的未签名 iPhone IPA。
- 标签 `vX.Y.Z`（或 `vX.Y.Z-beta.N`）：在此仓库中创建 GitHub 发布，所有文件都使用稳定名称（Windows 和 Mac 安装程序、Linux 软件包和便携文件夹、Android 和 iOS 工作流为该提交构建并测试过的 APK 和 IPA，以及更新程序的文件）；更新订阅源位于 `updates` 分支（`scripts/release-feeds.mjs`，参见 `release-notes/README.md`）；AUR 软件包 `uumail-bin` 也会发布（仅当设置了 `AUR_SSH_PRIVATE_KEY` 密钥时）。该分支不包含其他任何内容，并受保护，禁止删除和强制推送。当 GitHub 无法运行工作流时，可在一台 Windows 电脑上执行 `pnpm release`，以同样的方式发布 Windows 安装程序；此时订阅源只列出 Windows，因此 Mac 和 Linux 电脑会跳过该版本。
- 旧的 `LeisureLinux/UUMail-Releases` 仓库已归档：0.2.0-beta.2 及更早的版本仍向其请求更新，但发布不再写入该仓库。
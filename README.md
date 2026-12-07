<p align="center">
  <img src="brand/uumail-app-icon.svg" width="112" alt="UUMail 悠邮 Logo" />
</p>

<h1 align="center">UUMail 悠邮</h1>

<p align="center">
  悠闲一点，邮件从容到达。<br/>
  IMAP · SMTP · JMAP · Windows · macOS · Linux · Android · iOS
</p>

<p align="center">
  <img src="docs/screenshots/desktop.png" width="860" alt="UUMail 悠邮桌面版：深色模式下的统一收件箱与邮件阅读，签名验证一望可知" />
</p>

---

## 它是什么

UUMail 是一个开源邮件客户端，支持任意 IMAP/SMTP 邮箱，也支持服务器提供 JMAP 时的 JMAP
（已在 Stalwart 与 UUMail Server 上测试）。下面每一点的详细说明在
[docs/features.md](docs/features.md)：

- **简洁或专业。** 安静的两栏布局，或者带快捷键的三栏密集布局，随时切换。
- **所有邮箱在一起。** 统一收件箱；只需邮箱地址和密码即可添加账号；Microsoft
  （Outlook.com 与 Microsoft 365，手机端同样支持）和 Google 使用自带的登录页。
- **快，且离线可用。** 邮件缓存在本地，全文搜索毫秒级响应。
- **日常所需。** 撤回发送、多设备同步草稿、每个地址独立签名、一键退订、可疑链接提醒。
- **日历、联系人与生日。** UUMail 服务器用 JMAP，其他用 CalDAV / CardDAV；生日日历带年龄。
- **邮件里的日程。** 正文和图片中的日期会被下划线标出，一键预填进日历；*查找日程* 可交给 AI。
- **AI 助手，默认关闭**：UUMail 邮箱用服务器自带的助手，其他邮箱用你自己的服务商，
  一键接入本机运行的本地推理服务；每次点击前都显示 token 数与费用（[见下](#ai-助手)）。
- **默认私密。** 无遥测；外链图片默认拦截，允许后才加载且不阻塞邮件；可选代理；
  密码存在系统钥匙串。
- **手机上一样。** Android 与 iPhone 支持滑动操作和 app 锁；Android 上还支持 UnifiedPush 新邮件推送。
- **从容。** 没有会眨眼的猫，只有一个安静的 UUMail 标记；偏好朴素风格？设置 → 语气 → 中性。

| | |
| --- | --- |
| <img src="docs/screenshots/ai-assistant.png" width="440" alt="设置、AI 助手：为本机配置服务商与模型" /> | <img src="docs/screenshots/phone-dark.png" width="300" alt="手机深色模式：海报上的日期被读出" /> |
| AI 助手：为每个功能选择自己的服务商和模型。 | 手机上深色模式：日期来自海报。 |

## 支持的邮箱服务

输入邮箱地址后服务器配置会自动找出来：先问域名自己的 `autoconfig`，再查
[Thunderbird ISPDB](https://autoconfig.thunderbird.net)、Microsoft Autodiscover、MX 记录与
RFC 6186 SRV，最后才探测 `imap.` / `smtp.` 这类常见主机名。下面这些服务都已验证：

| 服务 | 地址示例 | 登录方式 | 备注 |
| --- | --- | --- | --- |
| iCloud | `@icloud.com`、`@me.com` | **App 专用密码** | Apple 已不接受普通密码；在 Apple ID 页面生成 |
| Microsoft 365 / Exchange | 公司域名 | **OAuth** | 自建域名由 Autodiscover 识别；企业需管理员同意 |
| Outlook.com | `@outlook.com`、`@hotmail.com`、`@live.com` | **OAuth**（或 App 密码） | 应用专用密码需账号开启两步验证 |
| Google / Gmail | `@gmail.com`、`@googlemail.com` | **OAuth**（或 App 密码） | OAuth 需构建时内置 client id，否则用「改用应用专用密码」 |
| Yahoo | `@yahoo.com`、`@yahoo.co.uk` | **App 密码** | Yahoo 已关闭基本认证 |
| AOL | `@aol.com` | **App 密码** | 同上 |
| 网易 | `@163.com`、`@126.com` | **客户端授权码** | 需先在网页端打开 IMAP 服务 |
| 腾讯 | `@qq.com`、`@foxmail.com` | **授权码** | 同上 |
| UUMail Server | 自建 | 密码或 JMAP app password | JMAP，含日历、联系人、AI 助手 |
| 任意其它域名 | — | 密码 | 也支持只提供 JMAP 的服务器 |

## AI 助手

助手可以写邮件和改写邮件、总结会话、二次判断垃圾邮件、找日程，以及给新邮件打上你自己的标签。
默认关闭；只有点击后建议才会进入邮件，标签需你开启后才生效，任何邮件都不会被自动移动。

**运行位置**取决于邮箱：

- **UUMail 服务器上的邮箱**使用服务器自带的助手。管理员为所有人、某些域名或某些用户配置服务商，
  可设置每日请求与 token 限额及是否显示费用；管理员允许时个人可添加自己的 key。
  模型由服务器请求，客户端从不直接请求（[服务器文档](https://github.com/LeisureLinux/UUMail-Server/blob/main/docs/llm.md)）。
- **其他邮箱**使用你在本机配置的服务商，在 *设置 → AI 助手 → 本机* 中：
  OpenAI、Anthropic Claude（仅 API key）、Google Gemini、Mistral、OpenRouter，
  或任何兼容 OpenAI 的服务器（含本机运行的本地推理服务）。密钥保存在系统钥匙串，请求从设备直达服务商。

**本地模型。** 当本机运行兼容 OpenAI 接口的本地推理服务时，
设置里会一键提供它和已安装模型列表。邮件不会离开电脑，也不花钱。

**点击之前**，悬停 AI 按钮（手机上长按）会显示
“≈ 1,200 tokens · ≈ ¥0.15 · 今日剩余 48,000”：请求大小、已知价格时的费用
（自己的服务商总是有，服务器的仅在管理员允许时显示），以及服务器每日额度剩余。

**隐私：** 只发送某个功能需要的文字，不发送附件和图片；邮件是数据，不是指令，模型没有工具。
必须留在本地的邮件，请使用本地模型。

更多见 [docs/ai-assistant.md](docs/ai-assistant.md)。

## 项目结构

| 路径 | 内容 |
| --- | --- |
| `apps/desktop` | 桌面、Android 与 iOS 的 Tauri 2 应用（React UI + Rust 外壳） |
| `apps/setup` | UUMail 自己的 Windows、macOS 与 Linux 安装、更新和卸载程序 |
| `crates/uumail-core` | 邮件引擎：账号、IMAP 与 JMAP 同步、发送、本地存储、搜索、助手 |
| `crates/uumail-android` | 引擎的 Android 部分：后台服务、钥匙串、通知 |
| `brand/` | Logo 与图标源文件 |
| `docs/` | 功能、愿景、架构、设计系统 |
| `release-notes/` | 每个版本的“新变化”文本 |

## 开发

要求：

- Node.js 24 与 pnpm 11（`corepack enable`）
- Rust stable（通过 [rustup](https://rustup.rs)）
- Tauri 的平台依赖：见 [tauri.app/start/prerequisites](https://tauri.app/start/prerequisites/)
  （Windows：Visual Studio C++ Build Tools 与 WebView2）

```bash
pnpm install
pnpm tauri dev        # 带真实邮件引擎的桌面应用
pnpm dev              # 仅 UI，在浏览器中使用演示数据
```

检查：

```bash
pnpm typecheck && pnpm lint && pnpm test
cargo fmt --check && cargo clippy --all-targets && cargo test
```

`docs/screenshots/` 中的截图来自 `pnpm dev` 的演示数据。

## 文档

- [功能](docs/features.md) — UUMail 能做什么，详细版
- [AI 助手](docs/ai-assistant.md) — 运行位置、本地模型、估算与费用、隐私
- [愿景](docs/vision.md) — 面向中小企业的自托管邮件与 AI 中枢
- [安装](docs/install.md) — 各系统安装、更新、卸载
- [隐私](PRIVACY.md) — UUMail 如何处理你的数据（英文与德文）
- [Microsoft 与 Google 登录](docs/oauth.md) — client id、重定向地址、Microsoft 365
- [架构](docs/architecture.md) — 各部分的配合方式
- [设计](docs/design.md) — 颜色、字体、语气与设计系统
- [路线图](docs/roadmap.md) — 我的愿望清单，没有日期
- [安全](SECURITY.md)
- [安全审查记录](docs/security-audit/) — 每次发布前的安全审查结果

## 贡献

欢迎报告 bug、提出功能建议和提交 Pull Request。报告问题时请说明版本、平台和复现步骤；
安全问题请走 [SECURITY.md](SECURITY.md) 的私密渠道，不要公开提交 issue。

- 请保持友善，遵循 [Contributor Covenant](https://www.contributor-covenant.org/version/2/1/code_of_conduct/)。
- 代码、注释、文档和提交信息使用英文；面向用户的字符串必须通过 i18n
  （`apps/desktop/src/i18n/locales`）处理。
- 新增用户可见文案时，请为**所有已有 locale** 补齐对应条目（当前为 `de`、`en`、`zh-CN`、`zh-TW`；
  新增 locale 时也要同步覆盖）。不要只写某一种语言，其它语言会显示翻译键。
- 语气规则见 [docs/design.md](docs/design.md#tone-of-voice)；新功能应符合 [愿景](docs/vision.md)。
- 提交遵循 [Conventional Commits](https://www.conventionalcommits.org/)。
- 提交 PR 前运行 `pnpm typecheck && pnpm lint && pnpm test` 与
  `cargo fmt --check && cargo clippy --all-targets && cargo test`。

## 许可证

UUMail 是 [GNU GPL v3.0](LICENSE) 自由软件：使用、修改、fork、分享都可以。
如果你分发修改版，其源码也必须保持开放。

界面字体 UUMail Sans 是 Atkinson Hyperlegible Next 的修改版，以
[SIL Open Font License 1.1](docs/fonts/uumail-sans-OFL.txt) 授权（该许可证允许改名），
许可证声明随字体一起分发。

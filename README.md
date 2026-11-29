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

## 为什么做这个 <a id="why-this-exists"></a>

试过的邮件客户端和自建邮件服务器，总有哪里不顺手。于是我按自己的习惯做了一个，
后来和 [UUMail Server](https://github.com/LeisureLinux/UUMail-Server) 一起开发——
那台服务器承载着我的日常邮件。

- **持续开发。** 修 bug、加功能，按节奏发布。
- **问题会修。** 发现了 bug？[开个 issue](https://github.com/LeisureLinux/UUMail-Client/issues/new/choose)
  我来看。一个人的项目，尽力而为，不承诺响应时间；但每条反馈都会读，安全问题优先
  （[SECURITY.md](SECURITY.md)）。
- **用 AI 写的。** 几乎所有代码都由 Claude 编写，配自动化测试与成文的安全审查。
  如果你不喜欢，完全理解，换一个用就好。
- **随便用、随便改。** 许可证只要求一件事：改过的版本继续开源。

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
- **邮件里的约会。** 正文和图片中的日期会被下划线标出，一键预填进日历；*查找约会* 可交给 AI。
- **AI 助手，默认关闭**：UUMail 邮箱用服务器自带的助手，其他邮箱用你自己的服务商，
  一键接入本机 Ollama 或 LM Studio；每次点击前都显示 token 数与费用（[见下](#ai-助手)）。
- **默认私密。** 无遥测；外链图片默认拦截，允许后才加载且不阻塞邮件；可选代理；
  密码存在系统钥匙串。
- **手机上一样。** Android 与 iPhone 支持滑动操作和 app 锁；Android 上还支持 UnifiedPush 新邮件推送。
- **从容。** 没有会眨眼的猫，只有一个安静的 UUMail 标记；偏好朴素风格？设置 → 语气 → 中性。

> **状态：** beta。能用，但会有粗糙的地方和变动。[路线图](docs/roadmap.md)记录了已完成和想做的事。

| | |
| --- | --- |
| <img src="docs/screenshots/ai-assistant.png" width="440" alt="设置、AI 助手：为本机配置服务商与模型" /> | <img src="docs/screenshots/phone-dark.png" width="300" alt="手机深色模式：海报上的日期被读出" /> |
| AI 助手：为每个功能选择自己的服务商和模型。 | 手机上深色模式：日期来自海报。 |

## 下载

全部在 [Releases 页面](https://github.com/LeisureLinux/UUMail-Client/releases)。
我主要在 Windows 和 Android 上使用；其他平台的构建由 GitHub 自动测试，但不是我的日常环境。

| 系统 | 文件 |
| --- | --- |
| Windows (x64) | `UUMail-windows-x64-setup.exe` |
| Windows ARM | `UUMail-windows-arm64-setup.exe` |
| macOS（Intel 与 Apple 芯片） | `UUMail-macos-universal.dmg` |
| Ubuntu / Debian | `UUMail-linux-x64.deb` · ARM：`UUMail-linux-arm64.deb` |
| Fedora / openSUSE | `UUMail-linux-x64.rpm` · ARM：`UUMail-linux-arm64.rpm` |
| Arch Linux | AUR：`yay -S uumail-bin` |
| Linux 便携版 | `UUMail-linux-x64-portable.tar.gz` · ARM：`UUMail-linux-arm64-portable.tar.gz` |
| Android | `UUMail-android.apk` |
| iPhone | `UUMail-ios.ipa`，仅侧载 |

文件名在各版本间保持一致，因此
`https://github.com/LeisureLinux/UUMail-Client/releases/latest/download/<文件名>`
永远指向最新版本。

Windows 和 macOS 的安装程序只装给当前用户，无需管理员密码，之后 UUMail 会自行更新。
Linux 的 .deb 和 .rpm 为所有用户安装并自行更新（会询问管理员密码）；AUR 包用 pacman 更新，
便携版不会自动更新。macOS 构建未经 Apple 签名，首次打开需要多一步操作。这些细节和卸载方法见
[docs/install.md](docs/install.md)。iPhone 构建未签名，需要侧载，方法和 iOS 的限制见
[docs/ios.md](docs/ios.md)。iPhone、iPad 与 Mac App Store 的签名构建目前走 TestFlight
（[docs/app-store.md](docs/app-store.md)），Android App Bundle 进入 Google Play 内部测试
（[docs/play-store.md](docs/play-store.md)）。UUMail 如何处理你的数据：[PRIVACY.md](PRIVACY.md)。

## AI 助手

助手可以写邮件和改写邮件、总结会话、二次判断垃圾邮件、找约会，以及给新邮件打上你自己的标签。
默认关闭；只有点击后建议才会进入邮件，标签需你开启后才生效，任何邮件都不会被自动移动。

**运行位置**取决于邮箱：

- **UUMail 服务器上的邮箱**使用服务器自带的助手。管理员为所有人、某些域名或某些用户配置服务商，
  可设置每日请求与 token 限额及是否显示费用；管理员允许时个人可添加自己的 key。
  模型由服务器请求，客户端从不直接请求（[服务器文档](https://github.com/LeisureLinux/UUMail-Server/blob/main/docs/llm.md)）。
- **其他邮箱**使用你在本机配置的服务商，在 *设置 → AI 助手 → 本机* 中：
  OpenAI、Anthropic Claude（仅 API key）、Google Gemini、Mistral、OpenRouter、Ollama，
  或任何兼容 OpenAI 的服务器。密钥保存在系统钥匙串，请求从设备直达服务商。

**本地模型。** 当本机运行 Ollama（`127.0.0.1:11434`）或 LM Studio（`127.0.0.1:1234`）时，
设置里会一键提供它和已安装模型列表。邮件不会离开电脑，也不花钱。

**点击之前**，悬停 AI 按钮（手机上长按）会显示
“≈ 1,200 tokens · ≈ ¥0.15 · 今日剩余 48,000”：请求大小、已知价格时的费用
（自己的服务商总是有，服务器的仅在管理员允许时显示），以及服务器每日额度剩余。
价格来自公开价目表与欧洲央行汇率，也可按服务商手动设置。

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

集成测试连接本地测试邮件服务器：

```bash
docker compose -f dev/mailserver.compose.yml up -d
```

`docs/screenshots/` 中的截图来自 `pnpm dev` 的演示数据。

## 文档

- [功能](docs/features.md) — UUMail 能做什么，详细版
- [AI 助手](docs/ai-assistant.md) — 运行位置、本地模型、估算与费用、隐私
- [愿景](docs/vision.md) — 我想做成什么样，以及绝不会做什么
- [安装](docs/install.md) — 各系统安装、Mac 首次启动、更新、卸载
- [iPhone](docs/ios.md) — 侧载与 iOS 的限制
- [App Store 与 TestFlight](docs/app-store.md) — 商店构建、CI 签名、还需手动完成的步骤
- [Google Play](docs/play-store.md) — App Bundle、CI 签名与上传、Play Console 配置
- [隐私](PRIVACY.md) — UUMail 如何处理你的数据（英文与德文）
- [Microsoft 与 Google 登录](docs/oauth.md) — client id、重定向地址、Microsoft 365
- [架构](docs/architecture.md) — 各部分的配合方式
- [设计](docs/design.md) — 颜色、字体、语气与设计系统
- [路线图](docs/roadmap.md) — 我的愿望清单，没有日期
- [贡献](CONTRIBUTING.md) — 提 issue 或 PR 前值得一看
- [安全](SECURITY.md)

## 许可证

UUMail 是 [GNU GPL v3.0](LICENSE) 自由软件：使用、修改、fork、分享都可以。
如果你分发修改版，其源码也必须保持开放。

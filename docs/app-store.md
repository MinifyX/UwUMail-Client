# App Store 中的 UUMail（TestFlight）

[Deutsch weiter unten](#uumail-im-app-store-testflight)

UUMail 在苹果系统上有两种发布形式。**GitHub 版本**保持原样：用于 Mac 的 DMG（附带自带的安装程序，可自动更新），以及用于 iPhone 侧载的未签名 IPA（[ios.md](ios.md)）。**App Store 版本**是同一个应用，由开发团队签名后上传到 App Store Connect，为 iPhone、iPad 和 Mac 提供统一的一个应用（Bundle ID `app.uumail`，通用购买）。目前它们**仅发布到 TestFlight**：尚未提交审核，CI 中也从不提交。

隐私政策：[PRIVACY.md](../PRIVACY.md)，发布于 <https://uwu.leisurelinux.cc/uumail/privacy>（也可在 设置 → 关于 中找到链接）。

## 商店版本的差异

|                    | iPhone/iPad：侧载 IPA         | iPhone/iPad：TestFlight               | Mac：DMG（GitHub）                    | Mac：App Store                                  |
| ------------------ | ----------------------------- | ------------------------------------- | ------------------------------------- | ----------------------------------------------- |
| Bundle ID          | `app.uumail`                 | `app.uumail`                         | `app.uumail.desktop`                 | `app.uumail`                                   |
| 签名者             | 由侧载者自行签名              | Apple Distribution，App Store 描述文件 | ad hoc（无 Developer ID）             | Apple Distribution + Mac Installer Distribution |
| 更新方式           | 来自发布页面的新 IPA          | TestFlight / App Store                | 自带更新器（功能 `self-update`）      | 由商店更新；未编入更新器                        |
| Cargo 功能         | 默认                          | 默认（与侧载版本相同的构建）          | 默认（`self-update`）                 | `--no-default-features --features store`        |
| 沙盒               | iOS 沙盒                      | iOS 沙盒                              | 无                                    | 有，`macos/Entitlements.mas.plist`              |
| 默认邮件应用       | —                             | —                                     | 安装程序，或 设置 → 邮件              | 设置 → 邮件                                     |
| 登录时打开         | —                             | —                                     | 安装程序的 LaunchAgent（`--autostart`） | 设置 → 邮件（系统登录项，macOS 13+）          |
| 隐私清单           | `apple/PrivacyInfo.xcprivacy` | 同上                                  | —                                     | 同上，位于 `Contents/Resources`                 |
| 后台刷新           | `BGAppRefreshTask`            | 同上                                  | 托盘                                  | 托盘                                            |

TestFlight 的 IPA 与同一次运行中侧载的 IPA 相同，只是随后重新签名：两者使用同一个构建。两者在 iPhone 上都没有更新设置（新版本来自应用的安装来源）。Mac App Store 版本知道自己是商店版（`distribution` 命令，功能 `store`）：没有更新设置，应用菜单中也没有"检查更新…"。

### 沙盒中的 Mac App Store 版本

- **没有更新器，也没有安装程序**：`tauri-plugin-updater`、更新源以及移交给安装程序的功能都不会被编译进来（由 `build.rs` 根据功能设置 `#[cfg(self_update)]`）。如果更新源地址或 `pkexec` 仍保留在程序中，`scripts/build-mas.mjs` 会直接失败。
- **权限声明**（`macos/Entitlements.mas.plist`）：网络客户端（邮件服务器、Microsoft、Google、发件人头像、AI 服务提供商）；网络服务端（Microsoft/Google 登录返回所用的 127.0.0.1 回环监听，遵循 RFC 8252，除此之外不监听其他任何端口）；用户选择的文件读写（待发送的附件，以及通过保存面板保存附件）。钥匙串条目归应用自有，无需权限声明。
- **安装程序原先的功能，现在位于 设置 → 邮件**（`src/macos_system.rs`）："将 UUMail 设为默认"会把 Launch Services 的 `mailto:` 处理程序设为应用自身的 Bundle ID；"登录时打开"会将应用注册为登录项（`SMAppService.mainAppService`，macOS 13+；macOS 可能会要求你在 系统设置 → 通用 → 登录项 中批准）。登录项会带着窗口打开 UUMail（它无法传递 `--autostart`）；关闭窗口后，它会像平常一样保留在菜单栏中。
- **数据**保存在容器中，即 `~/Library/Containers/app.uumail/Data/Library/Application Support/app.uumail`，而不是 DMG 版本所使用的位置。在两者之间切换意味着需要重新添加账户。
- **Info.plist**：`Info.mas.plist`（`mailto:` 协议，`ITSAppUsesNonExemptEncryption = false`），类别 `public.app-category.productivity`（来自 `bundle.category`），最低 macOS 11。
- **版本号**：三段式；`0.10.0-beta.2` 对应的正式版本号为 `0.10.0`。

### iPhone 和 iPad 上的后台刷新

`src/ios_refresh.rs` 在应用启动时注册 `BGAppRefreshTask` `app.uumail.refresh`（`Info.ios.plist` 中的 `BGTaskSchedulerPermittedIdentifiers`，以及 `UIBackgroundModes: fetch`）。每当 UUMail 进入后台，它会申请下一次唤醒（最早 15 分钟后）；唤醒时，它会运行一轮有时间上限的引擎任务（`Engine::refresh_all`，最多 25 秒）：每个账户的同步检查一次邮件，失败的连接立即重试一次，新邮件则通过常规的本地通知提醒。何时执行由 iOS 决定（它会学习应用的使用时间；在低电量模式或关闭了"后台 App 刷新"时不会执行）。不经过任何推送服务。测试方面：引擎的这一轮由 `crates/uumail-core/tests/integration/jmap_push.rs` 覆盖；在 CI 上，模拟器冒烟测试会检查任务在启动时已注册，并运行同样的一轮（`UUMAIL_REFRESH_NOW`），因为模拟器本身从不启动后台任务。在真机上，可在 Xcode 调试器中执行：
`e -l objc -- (void)[[BGTaskScheduler sharedScheduler] _simulateLaunchForTaskWithIdentifier:@"app.uumail.refresh"]`。
## 通过 CI 签名与上传

| 平台 | 工作流 → 任务 | 运行条件 | 作用 |
| --- | --- | --- | --- |
| iPhone/iPad | `ios.yml` → `app` | main、标签、手动运行；PR：仅模拟器 | 构建未签名的 IPA 和模拟器应用，并对后者进行冒烟测试 |
| iPhone/iPad | `ios.yml` → `testflight` | `v*` 标签、手动运行 | 取本次运行的未签名 IPA，设置构建号，嵌入 App Store 描述文件和隐私清单，签名（`scripts/ios-sign.sh`），用 `altool` 上传；产物 `UUMail-iOS-appstore-<sha>` |
| Mac | `mas.yml` → `build` | 标签、手动运行、涉及它的 PR | 构建未签名的通用 Store 应用并进行检查（`scripts/build-mas.mjs`）；读取 DMG 构建的 Cargo 缓存 |
| Mac | `mas.yml` → `testflight` | `v*` 标签、手动运行 | 用其描述文件和权限声明为应用签名，打包已签名的 `.pkg`（`build-mas.mjs --sign`），并上传；产物 `UUMail-mas-<sha>` |

两个签名任务都在全新的运行器上执行，不构建也不安装任何内容，并使用各自的钥匙串，结束时删除（`scripts/apple-ci.sh`）。构建任务不持有任何签名密钥（Mac 构建会获得每个构建都会编译进去的 OAuth 客户端 ID）。

- **构建号**（`CFBundleVersion`）：工作流的 `<run number>.<attempt>`（iPhone 用 `ios.yml`，Mac 用 `mas.yml`）。每次运行和每次重新运行都会递增，且两个平台各自独立，这是 App Store Connect 的要求。
- **Bundle ID 与描述文件**：`scripts/asc.mjs` 向 App Store Connect API 请求描述文件 `UUMail <iOS|macOS> App Store app.uumail`，它针对密钥中的证书生成；如果缺失或无效，会在同一次运行中重新生成，并且若 Bundle ID 缺失则会注册（`node scripts/asc.mjs bundle`；已于 2026-10-06 完成，平台为通用，无额外能力，本地通知、后台刷新和应用自有的钥匙串条目都不需要）。
- **查看构建**：`node scripts/asc.mjs builds` 列出最新构建及其处理状态（需设置 `ASC_KEY_ID`、`ASC_ISSUER_ID`、`ASC_KEY_PATH`）。上传后处理需 5–30 分钟；如果构建有问题，Apple 会发邮件通知。

手动开始上传：Actions → **iOS** 或 **Mac App Store** → Run workflow → `main`。

### 密钥（LeisureLinux/UUMail-Client）

| 密钥 | 内容 |
| --- | --- |
| `APPLE_TEAM_ID` | `7N8YX2CL7J` |
| `APPLE_ASC_KEY_ID` | App Store Connect API 密钥 ID（团队密钥，角色 App Manager） |
| `APPLE_ASC_ISSUER_ID` | 其 Issuer ID |
| `APPLE_ASC_KEY_P8` | 密钥本身（`AuthKey_….p8`，PEM 格式） |
| `APPLE_DISTRIBUTION_P12` | 含 **Apple Distribution** 证书及其私钥的 .p12 的 base64（iOS 和 Mac） |
| `APPLE_INSTALLER_P12` | 含 **Mac Installer Distribution** 证书及其私钥的 .p12 的 base64（用于 `.pkg`） |
| `APPLE_P12_PASSWORD` | 两个 .p12 的密码（末尾换行会被忽略） |

这些证书属于团队，与 UUMailLock 共用（将于 2027-10-06 到期；续期方法见 UUMailLock 的 docs/app-store.md）。描述文件会在下次运行时自动更新。

## 在 App Store Connect 中还需手动完成的步骤

1. **创建应用记录**：Apps → "+" → New App → 平台选择 **iOS** 和 **macOS**，名称 "UUMail"，选择主要语言，Bundle ID 选择 **app.uumail**（已注册），SKU 例如 `uumail`，完全访问权限。在创建之前，上传步骤会报错，提示没有应用与 Bundle ID 匹配；之前的构建、描述文件和签名步骤已经可以正常工作。
2. **TestFlight → 内部测试**：创建一个群组（例如 "Ich"），将自己加入，并勾选"自动分发构建版本"。之后每个处理完成的构建都会出现在 iPhone、iPad 和 Mac 的 TestFlight 应用中。
3. **出口合规**：构建中已作答（iOS 和 Mac 上 `ITSAppUsesNonExemptEncryption = false`：UUMail 仅使用 TLS 加密，与所有邮件应用一样）。如果 App Store Connect 仍然询问，选择："以上算法均不适用"（"None of the algorithms mentioned above"）。
## 后续：发布（目前尚未进行）

- **每个平台的商店页面**：名称 "UUMail"，副标题（例如 "Cute mail for every mailbox"）、描述、关键词（100 个字符）、支持网址（GitHub issues）、营销网址（<https://uwu.leisurelinux.cc>）、版权 "© 2026 LeisureLinux"、类别 Productivity（次要类别 Utilities）、隐私政策网址 <https://uwu.leisurelinux.cc/uumail/privacy>。
- **App 隐私**："你或你的合作伙伴是否收集数据？" → **否**（"Data Not Collected"）：邮件仅在设备与用户自己的服务器之间传输，AI 助手仅发送给用户设置并同意的提供商，没有任何内容会发送给开发者（与 `PrivacyInfo.xcprivacy` 一致）。
- **年龄分级**：所有问题均回答 "None"/"No"，即 4+（不受限制的网页访问：否；应用展示的是邮件，而非网页）。**价格**：免费。**内容版权**：无第三方内容。
- **AI（准则 5.1.2(i)）**：在首次发送之前，同意对话框会按提供商说明提供商名称及发送的内容；每个提供商单独同意，可在 设置 → AI 助手 中撤销（参见 [ai-assistant.md](ai-assistant.md)）。请在审核备注中说明这一点。
- **审核备注与演示账户**：App Review 需要一个可登录的邮箱：在 UUMail 服务器（IMAP/JMAP）上提供一个演示账户，其中包含若干邮件、一份邀请和一个联系人，并附上操作步骤："添加邮箱 → 电子邮件 … → 密码 …"。请说明 UUMail 是用户自有邮件账户的客户端；账户位于用户自己的邮件服务器上（关于账户删除，准则 5.1.1(v)：在 UUMail 中删除邮箱会删除应用为其存储的所有内容）。
- **截图**（PNG/JPEG，无透明通道）：iPhone 6.9" 1320×2868（或 6.5" 1284×2778）；iPad 13" 2064×2752（或 2048×2732）——因为应用运行于 iPad 上，所以需要；Mac 16:10，尺寸为 1280×800、1440×900、2560×1600、2880×1800 之一。
- **需留意的准则**：2.5.2（不下载代码——商店版本中没有更新器）、2.5.4（后台刷新仅用于检查邮件）、4.8（无需 Sign in with Apple：Microsoft 和 Google 的登录是为了访问用户自己的邮箱，而非 UUMail 账户）、5.1.1（隐私政策）。
- iOS 上的 Google 登录保持现状（iOS 暂停应用时使用回环重定向；Gmail 通过应用专用密码）——如果 App Review 询问，请说明。

## 状态（2026-10-06）

两条流水线均已完成到上传之前：iPhone/iPad 的 IPA（含 iPhone 与 iPad 支持、隐私清单、已声明的后台任务）以及通用 Mac `.pkg` 均已构建，并从 API 获取了 App Store 描述文件，完成签名与打包。上传本身停在 `Cannot determine the Apple ID from Bundle ID 'app.uumail' and platform 'IOS'`（以及 `'MAC_OS'`）：App Store Connect 中尚无 `app.uumail` 的应用记录（见"还需手动完成"中的第 1 步）。创建之后，依次在 Actions 中运行 iOS 和 Mac App Store 的 Run workflow，选择 `main`。

## 尚未尝试

搭建期间没有可用的 Mac 和 iPhone：构建和签名是在 GitHub 的运行器上完成的，但尚未在设备上启动。首次通过 TestFlight 安装时：

- iPhone/iPad：添加邮箱，用 Microsoft 登录，面容 ID 锁，通知；让应用在后台停留一段时间，看看新邮件是否会提醒（设置 → 通用 → 后台 App 刷新 已开启）；iPad 布局；
- Mac：窗口能在沙盒中正常弹出，Microsoft/Google 登录能通过回环正确返回，附件可以添加和保存，"将 UUMail 设为默认"可用，`mailto:` 链接能打开草稿，"登录时打开"出现在登录项中，并且任何地方都没有更新设置。

---

> 原文档还附有德语版本，内容同上；此处保留中文版以便阅读。


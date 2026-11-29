# UUMail 在 iPhone 上

与其他平台相同的应用和相同的引擎，由 [`iOS` 工作流](../.github/workflows/ios.yml) 为 iOS 构建。本页介绍该构建版本是什么、如何安装到手机上，以及 iOS 不允许 UUMail 做哪些事情。

## CI 构建的内容

在 `main` 分支上的每次运行都会产生两样东西，由两台 Mac 运行器并行构建：

| 产物 | 文件 | 说明 |
| --- | --- | --- |
| `UUMail-iOS-<commit>` | `UUMail-<version>-unsigned.ipa` | 用于真实 iPhone 的应用，**没有任何签名**（发布时命名为 `UUMail-ios.ipa`） |
| `UUMail-iOS-simulator-<commit>` | `UUMail-simulator.tar.gz` | 同一应用的 iOS 模拟器版本，用于冒烟测试 |

Xcode 项目不在本仓库中。`tauri ios init` 会在每次构建时于运行器上生成它，因此无需保持生成的 Xcode 文件夹同步。这里只保存 Tauri 生成项目所需的内容：`apps/desktop/src-tauri/tauri.ios.conf.json` 和 `Info.ios.plist`。

构建完成后，工作流会启动一个模拟器，安装 UUMail，运行它并检查引擎是否启动、网页视图是否绘制出第一屏（`scripts/ios-smoke.sh`），然后再次启动它以检查后台刷新（见下文）。该次运行的截图保存在冒烟测试产物中。涉及应用的拉取请求只会构建并冒烟测试模拟器版本的应用。

在打标签以及手动启动时，`testflight` 任务会为 App Store 签名同一个 IPA，并将其上传到 **TestFlight**，参见 [app-store.md](app-store.md)。

## 为什么 IPA 未签名

发布页面上的 IPA 从 CI 产出时完全没有签名——iOS 不会按原样安装它。已签名的版本仅发送到 TestFlight（[app-store.md](app-store.md)）；在 UUMail 进入 App Store 之前，若不使用 TestFlight，将其装到自己手机上的方法是使用一个侧载工具，它会在安装前用你自己的免费 Apple ID 为应用签名。

1. 从[发布页面](https://github.com/LeisureLinux/UUMail-Client/releases)下载 `UUMail-ios.ipa`。每个版本都包含 iOS 工作流为该提交构建并测试过的 IPA。（若要获取比最近一个版本更新的版本：使用 `main` 分支上某次工作流运行中的 `UUMail-iOS-…` 产物，解压后即可得到。）
2. 安装 [Sideloadly](https://sideloadly.io/)（Windows 或 macOS）或 [AltStore](https://altstore.io/)。
3. 连接 iPhone，将 `.ipa` 拖入该工具，使用你的 Apple ID 登录，然后让它完成安装。

使用免费 Apple ID 的代价是：应用在 **7 天**后会停止工作，需要重新安装；手机上同时最多只能有 **3** 个侧载应用。若使用付费开发者账户，应用可使用一年——这是唯一的区别，也是工作流构建 IPA 而不是与某个账户绑定的产物的原因。

## 哪些功能可用，iOS 不允许哪些

可用的功能：邮件引擎、账户、Microsoft 登录（Outlook.com 和 Microsoft 365）、IMAP 与 JMAP 同步、发送、离线存储与搜索、手机布局、滑动操作、作为应用锁的面容 ID、触感反馈、UUMail 运行期间到达的邮件通知、保存在 iOS 钥匙串中的密码，以及保存到"文件"应用中 UUMail 文件夹的附件。

不可用的功能：

- **应用处于休眠时的新邮件，由 iOS 决定何时送达。** iOS 不允许任何应用保持持续运行的服务，因此没有类似 Android 前台服务的机制。UUMail 会向 iOS 申请后台刷新（`BGAppRefreshTask` `app.uumail.refresh`，`src-tauri/src/ios_refresh.rs`）：每当应用进入后台，它会请求最早 15 分钟后被唤醒；唤醒时，每个账户都会检查一次邮件（最多 25 秒），新邮件则以本地通知的形式提醒。何时执行由 iOS 决定——它会学习你使用应用的时间规律，并在低电量模式或关闭了"设置 → 通用 → 后台 App 刷新"时跳过。真正的推送需要 APNs 和服务器。
- **附件只能在 UUMail 内部打开。** 图片、PDF 和文本会在查看器中显示；将文件交给其他应用需要 iOS 的分享面板，而该功能尚未接入。"保存"会将文件放入"文件"应用中的 UUMail 文件夹（"我的 iPhone → UUMail"）。
- **不支持打印。** 手机上的网页视图无法打印；待分享面板接入后再提供。
- **Google 登录只能靠运气。** Microsoft 通过 `app.uumail://oauth` 返回应用（[oauth.md](oauth.md#phones)）；Google 只允许回环重定向，而 Safari 位于前台时 iOS 会暂停 UUMail。请使用应用专用密码添加 Gmail。
- **没有应用内更新。** 新版本来自你安装应用的途径；若使用免费 Apple ID，无论如何你每 7 天都需要重新安装一次。
- **邮件中的描述文件和应用会被拒绝打开。** `.mobileconfig`、`.ipa`、`.shortcut` 和 `.wf` 只能保存，不能打开——配置描述文件可以向手机添加证书、VPN 或设备管理。

## 自行构建

你需要一台装有 Xcode 的 Mac：

```bash
pnpm install
pnpm --filter @uumail/desktop exec vite build
pnpm tauri ios init --ci
pnpm tauri ios dev          # 在模拟器中运行
```

`pnpm tauri ios build` 在最后的导出步骤需要一个 Apple 开发团队；应用在此之前已经构建完成。以下是 CI 所执行的命令：

```bash
bash scripts/ios-build.sh 0.2.0-dev out
```

添加依赖时需要注意一点：在 iOS 上，Cargo 构建的是静态库，链接由 Xcode 完成，因此某个 crate 的构建脚本中的 `cargo:rustc-link-lib=framework=…` 永远不会到达链接器。框架必须改为列在 `tauri.ios.conf.json` 的 `bundle > iOS > frameworks` 下——这就是其中包含 `SystemConfiguration`（DNS 解析器的系统设置）、`Vision`（读取图片中的文字，`crates/uumail-ocr`）和 `BackgroundTasks`（后台刷新）的原因。如果缺少某个框架，会出现 "Undefined symbols for architecture arm64" 错误。
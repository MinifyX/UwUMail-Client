# 在 Google Play 中的 UUMail（内部测试）

[Deutsch weiter unten](#uumail-in-google-play-interner-test)

**GitHub APK** 保持原样：arm64 架构，使用 `android.yml` 中的 UUMail 发布密钥签名，随每个版本一同发布，并自带更新器。**Play 版本**是同一个应用（`app.uumail`），但不含更新器，以 Android App Bundle 的形式提供 arm64 和 x86_64 两种架构（手机、平板、Chromebook），并在每个 `v*` 标签时上传到 Play Console 的**内部测试**轨道。除内部轨道外不会发布到其他任何地方，CI 也绝不会将版本提交审核或发布到正式轨道。

两者使用同一个密钥签名：Play 应用签名使用 UUMail 自己的发布密钥（证书 SHA-256 为 `de1cd496…e301`），并且两者使用相同的版本代码，因此可以互相覆盖安装。

## Play 版本省略的内容

Play 不允许应用在无合理理由（它可接受的理由）的情况下自行更新或请求 `REQUEST_INSTALL_PACKAGES`，因此此版本的新版本只能通过 Play 获取：

| | GitHub APK | Play 版本 |
| --- | --- | --- |
| Cargo 功能 | 默认（`self-update`） | `--no-default-features --features store` |
| `updates.rs`、订阅源及其依赖 | 有 | 不编译 |
| `REQUEST_INSTALL_PACKAGES` | 有 | 由 `src/play/AndroidManifest.xml` 移除 |
| Kotlin 中的 APK 安装器 | 有 | 由 R8 移除（`BuildConfig.SELF_UPDATE`） |
| 更新设置 | 有 | 隐藏（`distribution` 返回 `store`） |

`play.yml` 为 Gradle 设置 `UUMAIL_ANDROID_PLAY=1`，并将功能传递给 Tauri，同时使用不含 `plugins.updater` 的配置（否则其订阅源会被打包进程序）。随后它会检查生成的 bundle，若权限、安装器或订阅源仍然存在则直接失败。若在 Play 版本之上安装 GitHub APK，则更新器会随该副本一起回归，因为它此时就是 GitHub 版本。

## CI 如何构建、签名与上传

| 工作流 → 任务 | 运行条件 | 作用 |
| --- | --- | --- |
| `play.yml` → `apk` | `v*` 标签、手动运行、涉及它的 PR | 构建未签名的 App Bundle（`tauri android build --aab`，arm64 + x86_64），检查两种 ABI 是否都已包含；不使用签名密钥 |
| `play.yml` → `play` | `apk` 之后 | 在一个不构建任何内容的全新运行器上：用 `jarsigner` 为 bundle 签名，检查证书，将其保存为产物 `UUMail-Play-<sha>`（保留 14 天），并用 `scripts/play.mjs` 上传 |

`play.yml` 与发布工作流和 Android 工作流并行运行，而不在其内部：Play 的问题永远不会阻塞 GitHub 发布。`apk` 任务（命名与 android.yml 中的一致，使用相同的缓存键）读取 main 分支保存的 Rust 和 Gradle 缓存，因此只有 x86_64 和 UUMail 本身需要重新编译。推送到 main 时不会运行它。

- **versionCode**：`major·10⁶ + minor·10⁴ + patch·10² + beta 编号`，正式版为 99（`node scripts/play.mjs version-code`），GitHub APK 与 Play 版本使用相同的代码：同一版本的 Play 应用与 GitHub APK 对 Android 而言是同一个构建。

  | 版本 | versionCode |
  | --- | --- |
  | `0.11.0-beta.4` | `110004` |
  | `0.11.0` | `110099` |
  | `1.2.3` | `1020399` |

  同一版本的每个测试版都低于其正式版，而正式版又低于下一版本的所有构建。minor、patch 和 beta 编号从 0（测试版从 1）开始，最大到 98；除 `-beta.N` 之外的预发布标识会失败。这些代码远低于 Play 的上限 2 100 000 000。没有运行编号：同一版本重新构建得到的代码相同。Android 会用相同代码的 APK 覆盖安装，但 Play 会拒绝它——新上传需要新版本号。上传前，`scripts/play.mjs` 会检查该代码高于 Play 各轨道中已发布的所有代码（上传到已废弃草稿中的 bundle 不计入），否则会停止并提示"提高版本号"。
- **从旧方案切换（仅一次）**：直到 0.11.0-beta.4，GitHub APK 的代码为 `major·10⁹ + minor·10⁷ + patch·10⁵ + 运行编号`（例如 `110000120`），高于所有新代码。Android 不会用较低的代码覆盖它：拥有此类 APK 的用户需要卸载 UUMail 一次，然后安装新的 APK 或 Play 应用（账户需要重新设置；若使用 UUMail 账户，设置会恢复）。相关说明位于下一版本的 `release-notes/README.md` 中。
- **更新内容**：来自 `release-notes/<version>.json`，为商店页面每个 `de-*` 语言提供德语、每个 `en-*` 语言提供英语，并在换行处裁剪至 Play 的 500 字符限制。
- **发布状态**：`completed`（测试者会立即收到）。若应用在 Play Console 中仍是草稿，Google 只接受草稿版本；此时脚本会创建草稿发布并留下提示。这种情况下请手动发布。
- **查看轨道**：`node scripts/play.mjs tracks` 列出每个轨道及其版本（需设置 `PLAY_SERVICE_ACCOUNT_PATH` 指向服务账户的 JSON 密钥）。

手动开始上传：Actions → **Google Play** → Run workflow。从标签运行时，会上传该版本。从 `main` 运行时，未发布的提交会以发布密钥签名后发给内部测试者（Play 需要上传密钥；bundle 的 JAR 签名并不是设备所安装的内容，Play 会为其交付的 APK 自行签名）。从其他分支运行时，只构建 bundle：签名任务不会在那里启动。

### 密钥（LeisureLinux/UUMail-Client）

| 密钥 | 内容 |
| --- | --- |
| `UUMAIL_ANDROID_KEYSTORE_BASE64` | 发布密钥库（PKCS12，别名 `uumail`），与 APK 所用的相同 |
| `UUMAIL_ANDROID_KEYSTORE_PASSWORD` | 其密码 |
| `UUMAIL_PLAY_SERVICE_ACCOUNT_JSON` | Google Cloud 服务账户的 JSON 密钥（见下文） |

若没有 `UUMAIL_PLAY_SERVICE_ACCOUNT_JSON`，`play` 任务仍会签名并保存 bundle，只会留下提示而不上传。
## 在 Play Console 中一次性设置

1. **创建应用**：Play Console → 创建应用 → 名称 "UUMail"，应用，免费。包名随第一个 bundle 一同确定：`app.uumail`。
2. **使用 UUMail 自有密钥进行 Play 应用签名**，必须在首次上传之前完成（之后无法更改）：测试和发布 → 应用完整性 → Play 应用签名 → *选择签名密钥* → **使用 Java 密钥库中现有的应用签名密钥**。下载 `pepk.jar` 以及页面提供的加密密钥，然后在手边放好发布密钥库，执行：

   ```bash
   java -jar pepk.jar --keystore=uumail-android.p12 --alias=uumail --output=uumail-pepk.zip --include-cert --rsa-aes-encryption --encryption-key-path=encryption_public_key.pem
   ```

   上传 `uumail-pepk.zip`。**上传密钥**是同一把密钥：CI 使用它签名。完成后删除该 zip 文件。
3. **手动上传第一个 bundle**：Google 只允许在 bundle 存在之后才通过 API 上传。Actions → Google Play → Run workflow（从最新的标签运行），下载产物 `UUMail-Play-<sha>`，然后进入测试和发布 → 测试 → **内部测试** → 创建新版本，上传 `.aab`。在*测试人员*下，用你的 Google 账户创建一个电子邮件列表（例如 "Ich"），并在手机上打开加入链接。
4. **服务账户**：在 Google Cloud 中（任意项目，例如 "uumail-play"），启用 **Google Play Android Developer API**，创建一个服务账户（无需角色），然后在 密钥 → 添加密钥 → JSON 下载其密钥。在 Play Console → 用户和权限 → 邀请新用户中，邀请该服务账户的地址，并为 UUMail 授予应用权限：**在测试轨道上发布应用**和**查看应用信息**。然后执行：

   ```bash
   gh secret set UUMAIL_PLAY_SERVICE_ACCOUNT_JSON -R LeisureLinux/UUMail-Client < uumail-play.json
   ```

   随后删除该 JSON 文件。从下一个标签开始，每个版本都会进入内部测试。
5. **内部测试轨道的要求**：在测试者看到构建之前，Google 需要完成商店页面的基本信息（应用详情、隐私政策 <https://uwu.leisurelinux.cc/uumail/privacy>）、数据安全（"不收集或共享任何数据"：邮件仅在设备与用户自己的服务器之间传输，AI 助手仅发送给用户设置的提供商）、内容分级问卷、目标受众（18 岁以上）、"包含广告：否"。

## 以后：超出内部测试（目前未进行）

封闭或开放测试，以及正式发布，都需要 Google 审核、截图（手机、7 英寸和 10 英寸平板、Chromebook）、1024×500 的功能图片；对于新的个人开发者账户，还需要先在封闭测试中招募 12 名测试者，持续 14 天。轨道由 `play.yml` 中的一个变量（`PLAY_TRACK`）控制。

## 状态（2026-10-20）

已完成：步骤 1–4（第一个 bundle，即 0.11.0-beta.4 / `110004`，已通过 API 上传，内部测试轨道已激活，测试者列表为 "Intern"），以及步骤 5 中的隐私政策、广告、数据安全、内容分级、目标受众和应用类别（通讯）。待完成：商店页面（文案、图标、功能图片、截图）和联系邮箱。

---

# UUMail 在 Google Play（内部测试）

Android 的 **GitHub APK** 保持不变（arm64、`android.yml`，随每次发布提供）。**Play 版本**是同一个应用 `app.uumail`，以 App Bundle 形式提供 arm64 和 x86_64。每个 `v*` 标签都会将其上传到 Play Console 的**内部测试**轨道，不再继续推进；CI 不会提交审核或正式发布。Play 应用签名使用 UUMail 自己的发布密钥，两者的版本代码相同，因此可以相互覆盖安装。

Play 版本没有自己的更新器，因为 Play 不允许：`--no-default-features --features store` 会去掉 `updates.rs` 及订阅源，`src/play/AndroidManifest.xml` 会移除 `REQUEST_INSTALL_PACKAGES`，R8 会移除 APK 安装器，更新设置也会被隐藏。`play.yml` 会在生成的 bundle 中检查这些内容。此版本的新版本只能通过 Play 获取。

- **`play.yml`**：`apk` 任务构建未签名的 bundle（读取 main 分支的缓存）；`play` 任务在全新运行器上用 `jarsigner` 签名，检查证书，将其保存为产物 `UUMail-Play-<sha>`，并通过 `scripts/play.mjs` 上传。它与发布工作流并行运行，因此永远不会阻塞发布。
- **versionCode** = `主版本·10⁶ + 次版本·10⁴ + 修订版·10² + 测试版编号`，正式版为 99（`0.11.0-beta.4` → `110004`，`0.11.0` → `110099`，`1.2.3` → `1020399`）。GitHub APK 与 Play 版本使用相同的代码，且不含运行编号。次版本、修订版和测试版编号的上限为 98，预发布标识仅支持 `-beta.N`。同一版本重新构建得到的代码相同；Play 会拒绝它，因此需要提高版本号。上传前，脚本会与各轨道中的代码进行比对（被丢弃的草稿不计入）。
- **一次性切换**：直到 0.11.0-beta.4，GitHub APK 的代码仍采用旧方案（例如 `110000120`），高于所有新代码。持有此类 APK 的用户需要先卸载 UUMail 一次，然后安装新的 APK 或 Play 应用（账户需要重新设置；若使用 UUMail 账户，设置会恢复）。相关说明将写在下一版本的 `release-notes/README.md` 中。
- **更新说明**：来自 `release-notes/<version>.json`（德语用于商店列表中的每个 `de-*` 语言，英语用于每个 `en-*` 语言），并在换行处裁剪至 500 字符。
- **发布状态**：`completed`；如果应用在 Play Console 中仍是草稿，脚本会创建草稿版本。

该版本的 `UUMAIL_PLAY_SERVICE_ACCOUNT_JSON` 密钥为服务账户的 JSON 密钥。若没有此密钥，则只签名并保存产物，不上传。
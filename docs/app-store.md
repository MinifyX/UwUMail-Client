# Apple 平台（iOS / macOS）状态

UUMail 的桌面版可以构建 macOS DMG，仓库里也保留了 iOS / Mac App Store 的构建与签名脚本。但**这些 Apple 平台版本尚未经过真机测试，也没有提交到 App Store 或 TestFlight**。因此下面不提供安装链接、TestFlight 入口或商店步骤——都还没到那一步。

当前经过实际使用和验证的平台是 **Windows 与 Android**；Linux 的 `.deb` 提供构建但同样不是日常验证环境。macOS DMG 与 iOS 构建请视为「可编译、未验证」，遇到问题请按 [SECURITY.md](../SECURITY.md) 之外的方式在 GitHub issues 反馈。

## 已经确认的

- macOS 通用 DMG（`UUMail-macos-universal.dmg`）由 CI 构建；未做 Apple 公证/签名，首次打开需要在「系统设置 → 隐私与安全性」里手动允许。
- iOS 构建来自同一套 Tauri 代码，CI 能产出未签名 IPA，但没有在 iPhone / iPad 上跑过完整流程。
- 《隐私政策》见 [PRIVACY.md](../PRIVACY.md)。

## 尚未验证 / 暂不提供

- App Store 与 TestFlight 的签名、上传、审核流程；
- Mac App Store 的沙盒版本；
- iPhone / iPad 上的后台刷新、通知、登录与附件；
- 各平台的商店页面与截图。

仓库里的 `ios.yml`、`mas.yml`、`docs/ios.md` 及相关脚本是给将来准备商店版本时用的；在真机测试完成之前，不应当作可用流程来看待。

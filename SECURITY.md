# 安全

UUMail 处于积极开发中，几乎完全由 AI（Claude）编写。它由一个人维护，因此不保证响应时间，但安全报告优先于一切，并会在我力所能及的最快时间内修复和发布。

## 支持的版本

只有最新版本会获得安全修复：最新的稳定版和最新的测试版。已安装的应用会自动更新；请保持更新开启。

## 报告漏洞

安全问题请**不要公开提交 issue**。请改用 GitHub 的[私密漏洞报告](https://github.com/LeisureLinux/UUMail-Client/security/advisories/new)，或私下联系我（[@LeisureLinux](https://github.com/LeisureLinux)），并请求一个安全的沟通渠道。

请尽量提供以下信息：

- UUMail 版本和操作系统（Windows、macOS、Linux 或 Android）；
- 攻击者能够达成什么目的，以及需要满足哪些条件（例如"发送一封邮件"或"处于同一 Wi-Fi 下"）；
- 能够复现该问题的最简步骤或示例邮件。

在公开细节之前，请先给我机会发布修复。修复发布后，如果你愿意，我很乐意在发行说明中致谢。

## 哪些问题属于范围

以下问题尤为值得关注：**收到的邮件**在显示内容之外能做的任何事（运行代码、读取文件或其他邮件、泄露密码、绕过图片屏蔽或附件警告）；登录和 TLS 处理中的弱点；任何能让更新安装非官方、未签名 UUMail 发行版的问题；在 Android 上，任何其他应用能让 UUMail 执行或读取的操作，或绕过应用锁的方法。

以下问题不在范围内：需要同一用户身份下已有恶意软件运行的问题、缺少代码签名（已知，参见审计报告），以及不涉及 UUMail 自身缺陷的社会工程。

## 审计

这些审计由 Claude 完成，并非由独立的安全公司进行。

- [2026 年 9 月 — 0.2.0-beta.1](docs/security-audit.md)
- [2026 年 9 月 — Android 应用及后续更改](docs/security-audit.md#addendum--the-android-app-and-changes-after-020-beta1)
- [2026 年 9 月 — 9 月 17 日以来的更改](docs/security-audit.md#addendum--changes-since-17-september-2026)
- [2026 年 9 月 23 日 — 账户设置、应用外壳、发布流水线、隐私代理](docs/security-audit-2026-09-23.md)
- [2026 年 9 月 30 日 — 标签、服务器为其他邮箱提供的 AI、整个代码仓库](docs/security-audit-2026-09-30.md)
- [2026 年 10 月 5 日 — 0.10.0-beta.1：邮件框架、定时发送、邀请、账户功能](docs/security-audit-2026-10-05.md)
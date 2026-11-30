# AGENTS.md — UUMail-Client 项目说明

> 本文件是本项目给 AI 编码助手的项目级指令。全局最高级规则见 `~/.pi/agent/AGENTS.md`。

UUMail 悠邮是一个 Tauri 2 邮件客户端（桌面 / Android / iOS），使用自研邮件引擎。
计划见 `docs/roadmap.md`，架构见 `docs/architecture.md`。

## 目录结构

- `crates/uumail-core`：邮件引擎（IMAP / SMTP / JMAP、缓存、同步、联系人、邀请）
- `crates/uumail-android`、`crates/uumail-ocr`：Android 接入、OCR
- `crates/uumail-tnef`、`crates/uumail-labels`：从 UUMail Server 逐字节复制而来，**不要在此修改**；改动应在 Server 中完成再重新复制；这两个 crate 不依赖其他 uumail crate
- `apps/desktop`（UI 在 `src/`，Shell 在 `src-tauri/`）与 `apps/setup`：React / Vite / Vitest，pnpm workspace
- `dev/stalwart.sh`：JMAP 集成测试的 Stalwart 测试服务器
- `packaging/`：AUR 与 Android 打包；`scripts/`：发布、商店与 smoke 测试脚本

## 常用命令

- 除 CI 中的命令外：`pnpm format:check`（根目录，Prettier + Tailwind 插件）与 `node --test "scripts/*.test.mjs"`
- 第二次 clippy（MAS 变体）：`cargo clippy -p uumail-desktop --no-default-features --features store --locked -- -D warnings`
- JMAP 测试：先运行 `dev/stalwart.sh`，再执行 `UUMAIL_TEST_JMAP=http://127.0.0.1:8080 cargo test -p uumail-core --test integration stalwart::`
- 单项测试：`pnpm --filter @uumail/desktop test` 或 `cargo test -p uumail-core <filter>`
- Tauri 相关 crate（`apps/*/src-tauri`）本机不要直接编译，按 CI 方式验证

## 注意事项

- `apps/desktop/src-tauri/gen/android` 是生成目录；`dist/` 不要手工修改
- 公共 UI 来自 `@uwusuite/design`（GitHub release tarball，integrity 锁定在 lockfile 中）；要改动应在上游仓库改并升版本，不要在此复制实现
- 每个平台有独立的 Tauri 配置（`tauri.{macos,mas,ios,android}.conf.json`），改配置时要同步维护
- Android versionCode 从版本号计算得到（见 `docs/play-store.md`）
- 发布资产只含 Windows x64、macOS universal、Linux amd64 `.deb`、Android APK，以及仅给更新器用的文件；不发布 rpm / ARM / AUR / 商店包
- 签名私钥存储在本机 `~/.config/uumail-release/` 与 GitHub Actions secrets 中，**绝不能提交进 git**（`signing/` 已在 `.gitignore`）

## 版本与发布

- 在 `Cargo.toml` 中提升 workspace 版本，新建 `release-notes/<version>.json`（需含 `de` / `en` / `zh` 字段），推送发布提交到 `main`，等 Desktop / Android CI 跑完，再打 `v<version>` 标签
- 发布工作流：`.github/workflows/release.yml`；轻量 `.deb` 构建：`linux-deb.yml`
- 本地 Windows 安装程序：`pnpm release`（`scripts/release.mjs`），需要干净的 git 树、已推送的标签和签名密钥

## 安全

- 关键路径：`crates/uumail-tnef`（解析器）、`crates/uumail-core`（IMAP / SMTP / JMAP、OAuth、HTML 清理、Keystore）、`crates/uumail-ocr`、邮件框架，以及 `apps/desktop/src-tauri` 中的 Tauri commands / capabilities
- 每次发布前必须做一次安全审查：手动检查上次发布标签以来的 `git diff`，覆盖关键路径、构建与发布流水线
- 审查结果写入 `docs/security-audit/<version>.md`（结构见 `docs/security-audit/README.md`），随版本一起提交
- 审查由 Claude 完成，不是独立安全公司；漏洞报告走 `SECURITY.md` 中的私密渠道

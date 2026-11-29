# 为 UUMail 做贡献

感谢你愿意提供帮助！

## 请先阅读

UUMail 正在积极开发中（参见[为什么有这个项目](README.md#why-this-exists)）。这意味着：

- **欢迎报告 bug，并会修复。** 请使用 bug 模板，并说明你使用的版本和平台。目前由一个人尽力维护，因此不保证响应时间。
- **同样欢迎功能建议和 pull request。** 我来决定哪些内容会进入应用，因此对于不符合[愿景](docs/vision.md)的内容，我可能会拒绝。双方都不必介意。
- 想让 UUMail 朝别的方向发展？可以 fork 它，这正是许可证的用意。
- 这里几乎所有代码都由 AI（Claude）编写，因此你在贡献时使用 AI 也没问题。只需确保它能够构建，并且检查全部通过。

## 基本规则

- 请保持友善。本项目遵循 [Contributor Covenant](https://www.contributor-covenant.org/version/2/1/code_of_conduct/)。
- 代码、注释、文档和提交信息均使用英文。
- 面向用户的字符串需通过 i18n（`apps/desktop/src/i18n/locales`）处理，并同时提供英文和德文条目。请阅读 [docs/design.md](docs/design.md#tone-of-voice) 中的语气规则。
- 新功能应符合[愿景](docs/vision.md)：保持小而专注的核心。

## 提交规范

采用 [Conventional Commits](https://www.conventionalcommits.org/)：
`feat(sync): …`、`fix(ui): …`、`docs: …`、`chore(ci): …`。
作用域（scope）：`ui`、`core`、`sync`、`smtp`、`store`、`ci`、`brand`。

## 提交 Pull Request 之前

```bash
pnpm typecheck && pnpm lint && pnpm test
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

如果你改动了邮件的显示方式（阅读器的框架、链接、快捷键或日期），jsdom 无法呈现 WebKit 中的效果，因此还需要在真实的 WebKit 和 Chromium 中打开浏览器演示版中的一封邮件并逐一点击验证（需要 Docker）：

```bash
pnpm --filter @uumail/desktop build && scripts/webkit-links.sh
```

安全问题：请不要公开提交 issue，参见 [SECURITY.md](SECURITY.md)。

## 许可

提交贡献即表示你同意你的贡献以 GPL-3.0 许可证授权。
# 安全审查 / Security audit

每次发布前，对上次发布标签以来的改动做一次安全审查，结果写入本目录：

```
docs/security-audit/<version>.md     例如 v26.11.4.md
```

## 谁来审查

由 Claude 审查，并非独立的安全公司。不提供逐步利用方法。报告漏洞请按 [SECURITY.md](../../SECURITY.md) 的私密渠道。

## 审查范围（至少）

- 收到的邮件、附件、链接、HTML 清理、远程内容、危险文件、URI 协议
- 账号、OAuth、密钥链、TLS
- 本地缓存、JMAP/IMAP/SMTP 同步、Tauri commands 与 capabilities
- 构建、签名与发布流水线

## 报告结构

每份报告沿用以下结构（详见已发布版本的报告）：

1. 标题与范围：版本、基于哪个 `git diff <last-tag>...HEAD`、大致行数、重点模块
2. `## Counts`：按严重程度（Critical/High/Medium/Low/Info）统计 Found / Fixed / Open
3. `## Findings`：表格，列为 ID / Severity / Area / Location / Cause / Fix / Status
4. `## Checked and fine`：确认无问题的关键路径
5. 结尾注明"由 Claude 完成，非独立安全公司；报告漏洞见 SECURITY.md"

## 发版流程

1. 版本与 release notes 准备好之后、打 tag 之前完成审查，报告与版本一起提交到 `main`
2. 报告文件名用完整版本号（含 `v`），例如 `v26.11.4.md`
3. 若发现 Critical/High，先修复再发版；Medium 尽量修复；Low/Info 可记录为可接受风险

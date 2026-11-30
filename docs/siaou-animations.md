# 小悠 (SiaoU) 动画

小悠 (SiaoU) 是那个平静的信封吉祥物，会对邮件中发生的事情做出反应：窗口一角的短场景（客串镜头）、AI 助手工作时小悠 (SiaoU) 的思考动画，以及空状态插图中的小幅闲置动作。所有内容都位于 `apps/desktop/src/components/siaou/`，从网页邮件端（UUMail-Webmail，文件名和场景相同）移植而来；只有"触发条件"中列出的调用位置，以及"与网页邮件端的差异"中的少数差别，才是本应用自己的内容。

## 规则

- 简短：一个客串镜头持续 1.3–2 秒，然后自动消失。一个会替换另一个，不会排队。
- 绝不妨碍操作：舞台为 `position: fixed`，自身及每个 SVG 部件都设置了 `pointer-events: none`，并带有 `aria-hidden`。它从不改变布局。位于对话框之下（`z-index: 45`），内容之上；宽屏时位于右下角，手机（Android 和 iOS）上位于写邮件按钮上方，并避开底部安全区域。
- 轻量：内联 SVG 和 CSS 关键帧，无图片，无动画库。客串镜头的图形及其 CSS（`Cameos.tsx`、`cameos.css`）是一个懒加载的代码块，在小悠 (SiaoU) 可以移动时，于网页视图空闲期间获取；设置关闭时不获取任何内容。
- 形象统一：所有场景都复用 `小悠 (SiaoU)`、`Paw`、`Sticker`（白色模切边缘）、`Letter`、`Heart`、`Star`、`Shadow`，以及来自 `小悠 (SiaoU).tsx`/`scenes.tsx` 的 `NYU` 调色板，绘制在场景 320 × 220 的画布上，小悠 (SiaoU) 缩放为 0.4 倍，描边 6 px，贴纸边缘 18 px。

## 设置

设置 → 外观 → **小悠 (SiaoU) 动画**：`on`（默认）/ `reduced` / `off`。它对应 `Settings.nyuAnimations`，是整个应用及其中每个邮箱（无论是否为 UUMail）共用的一项设置，与其他设置一起保存在设备上（`uumail.settings`）。与其他跟随账户的设置一样，它会与在 设置 → 邮箱 中选定的 UUMail 账户同步（`settingsSyncAccount`，参见 `state/accountSync.ts`），使用设置扩展键 `nyu.animations`（同步键保持不变）（`"on" | "reduced" | "off"`，参见 `lib/settingsSync.ts`），与网页邮件端使用的键相同。没有 UUMail 账户时，它只保存在设备上。

`level.ts` 将其解析为 `小悠 (SiaoU)Level`：

| 设置 | 通用动画解析为减弱（设置为"关"，或"系统"且 `prefers-reduced-motion: reduce`） | 级别 |
| ---- | ---- | ---- |
| on | 否 | `full` |
| on | 是 | `reduced` |
| reduced | 任意 | `reduced` |
| off | 任意 | `off` |

本应用没有可能隐藏吉祥物的服务端品牌，因此与网页邮件端的 `level.ts` 不同，这里没有 `mascot` 输入。

- `full`：一切都会动。
- `reduced`：完全不动。具有含义的客串镜头（已发送、已归档、已移入垃圾箱、已删除、生日、联系人、深夜）以静态图片形式出现，最多 1.4 秒；装饰性的镜头（偷看、照片）则不出现。闲置循环、眨眼和标志跳动都会停止。`小悠 (SiaoU)Thinking` 显示为静态图片。
- `off`：没有客串镜头；`小悠 (SiaoU)Thinking` 显示其 `fallback`（原来的圆点或加载指示器）。空状态保留静态插图。

`prefers-reduced-motion` 由操作系统通过网页视图提供（Windows、macOS、Linux、Android 的"移除动画"、iOS 的"减弱动态效果"）。

`useApplySiaoULevel()`（在 `App` 中调用一次）将级别写入 `<html data-nyu="…">`（为兼容而保留）；对于 `reduced` 和 `off`，`siaou.css` 会停止 `.siaou-host` 内的所有动画。在组件中使用 `useSiaoULevel()`，在 React 之外使用 `current小悠 (SiaoU)Level()`。

## 组件

| 文件 | 内容 |
| --- | --- |
| `level.ts` | `resolve小悠 (SiaoU)Level`、`use小悠 (SiaoU)Level`、`current小悠 (SiaoU)Level`、`useApply小悠 (SiaoU)Level` |
| `cameo.ts` | 客串镜头存储（zustand）及 API：`play小悠 (SiaoU)(name, { key?, hat? })`、`playFirst小悠 (SiaoU)(choices)`、`finish小悠 (SiaoU)(id)`，以及 `CAMEOS` 表（时长、减弱时显示、优先级、冷却时间） |
| `occasions.ts` | 纯规则：`isBirthdayToday`、`contactFor`、`photoCount`、`openCameos(mail, contacts, now)`；重新导出 `isLateNight`、`seasonalHat` |
| `小悠 (SiaoU)Stage.tsx` | 在根组件（`App`）附近挂载一次；懒加载 `Cameos.tsx` 并显示当前的客串镜头 |
| `Cameos.tsx` + `cameos.css` | 客串镜头的图形及其关键帧（懒加载代码块） |
| `hats.tsx` | `小悠 (SiaoU)Hat`：派对帽、圣诞帽、睡帽，使用小悠自身的坐标系（作为 `front` 传入）；`Hat` 类型、`isLateNight`、`seasonalHat` |
| `小悠 (SiaoU)Thinking.tsx` | `<小悠 (SiaoU)Thinking size="md" \| "sm" fallback={…} />`，用于 AI 加载状态 |
| `scenes.tsx` | 空状态场景，现已带有闲置动作（`siaou-zzz`、`siaou-steam`、`siaou-sweep`、`siaou-wonder`），并在深夜的收件箱清空场景中加入睡帽 |
### 客串镜头

| 名称 | 画面 | 时长 | 减弱时 | 优先级 | 冷却时间 |
| --- | --- | --- | --- | --- | --- |
| `peek` | 小悠 (SiaoU) 弹出，手持一封信，眼睛从左到右阅读（季节性帽子） | 1.3 s | 隐藏 | 0 | 12 s |
| `photos` | 眼睛闪亮的小悠 (SiaoU) 拿着相机，闪光，一张宝丽来照片滑出 | 1.5 s | 隐藏 | 1 | 1 min |
| `night` | 戴着睡帽的小悠 (SiaoU) 在月亮下摇晃，冒出 zzz | 1.8 s | 静态 | 1 | 45 min |
| `friend` | 开心的小悠 (SiaoU) 被挤压变形，爱心飘起 | 1.6 s | 静态 | 1 | 每位发件人 5 min |
| `sent` | 信件卷起，沿虚线轨迹飞走，小悠 (SiaoU) 挥手 | 1.8 s | 静态 | 2 | – |
| `archived` | 信件落入箱子，箱盖合上，爱心印章，小悠 (SiaoU) 蹦跳 | 1.5 s | 静态 | 2 | – |
| `trashed` | 垃圾桶盖打开，信件落入，小悠 (SiaoU) 挥手告别 | 1.5 s | 静态 | 2 | – |
| `deleted` | 垃圾桶盖伴随一股烟雾猛然合上，伤心的小悠 (SiaoU) | 1.7 s | 静态 | 2 | – |
| `birthday` | 戴着派对帽、欢呼的小悠 (SiaoU)，彩纸爆开 | 2 s | 静态 | 3 | 每位发件人每天一次 |

当更高优先级的镜头仍在播放、其键处于冷却中，或标签页处于隐藏状态时，某个镜头会被忽略。每个镜头的静止姿态（无动画）就是关键画面，`减弱`模式下显示的正是它；所有部件都在镜头的整个时长内动画（`--siaou-cameo-ms`）。

## 触发条件

| 情形 | 位置（应用，`apps/desktop/src/`） | 调用 |
| --- | --- | --- |
| 邮件已发送（包括撤销时间内） | `features/compose/Composer.tsx`，在邮件交出之后立即调用（已发送或已排入撤销队列） | `play小悠 (SiaoU)("sent")` |
| 已归档 | `lib/queries.ts` 的 `useMessageActions().archive`（列表、阅读器、手机阅读器、滑动、多选）；`features/shell/commands.ts`（"e"） | `play小悠 (SiaoU)("archived")` |
| 移入垃圾箱 / 永久删除 | `lib/queries.ts` 的 `trashMail` | `play小悠 (SiaoU)("trashed")` / `play小悠 (SiaoU)("deleted")` |
| 打开邮件 | `features/mail/siaouOnOpen.ts` 的 `use小悠 (SiaoU)OnOpen(detail)`，在 `ThreadReader` 和 `MobileReader` 中每个会话调用一次 | `playFirst小悠 (SiaoU)(openCameos(…))` |
| AI 工作中 | `features/assist/ComposeAssist.tsx` 的 `Thinking`（撰写、摘要、垃圾邮件检查），`features/dates/EventsBar.tsx` 的"用 AI 检查"，以及 `features/assist/settings/LabelSettings.tsx` 的"为近期邮件添加标签"，均通过 `Button busyIndicator` | `<小悠 (SiaoU)Thinking fallback={dots} />`，`<小悠 (SiaoU)Thinking size="sm" fallback={<Spinner />} />` |
| 收件箱清空 / 搜索无结果 / 错误 | `EmptyState` 场景 `inbox`（昏昏欲睡）、`search`（放大镜扫过，"?" 摇晃）、`loadError`（困惑，"?" 摇晃） | 仅 CSS |

`openCameos` 为打开的邮件排列场景顺序，`playFirst小悠 (SiaoU)` 会播放第一个可以播放的场景：发件人今天过生日（来自通讯录的联系人，闰年 2 月 29 日在其他年份以 2 月 28 日计）→ 邮件未读且发件人是联系人（网页邮件端没有收藏功能，因此"通讯录中的人"即视为收藏或常用联系人）→ 带有附件照片（非内嵌的 `image/*`，不含 SVG/图标）→ 深夜（当地时间 23:00–04:59）→ 偷看场景，在 12 月 1 日至 26 日戴圣诞帽，在 12 月 31 日和 1 月 1 日戴派对帽。发件人是会话中最新的、不是由本人任一邮箱（应用中的所有账户，无论是 UUMail 还是 IMAP）撰写的邮件；"未读"指会话首次到达时的已读状态，即在打开前被标记为已读之前的状态。

联系人：优先使用已加载的联系人（来自联系人视图、联系人卡片或生日导入之后），否则调用 `backend().knownContacts()`，即 Tauri 命令 `list_contact_cards`，参数 `look: false`：它读取来源已知的邮箱的通讯录（UUMail 账户的 JMAP 联系人，之前发现或手动输入的 CardDAV），并且绝不会为外部 IMAP 邮箱启动 CardDAV 搜索，这类搜索仍需等到打开联系人时才进行。小悠 (SiaoU) 关闭时不读取任何内容。场景会等待账户和这些联系人，最多 2.5 秒，然后使用已有的内容播放。演示后端会返回其示例通讯录（Noah 的生日是 9 月 30 日）。

`Button` 有一个可选的 `busyIndicator`（以及导出的 `Spinner`），因此任何 AI 按钮在忙碌时都可以显示 `<小悠 (SiaoU)Thinking size="sm" fallback={<Spinner />} />`，而不是圆环。
## 与网页邮件端的差异

- 没有品牌相关逻辑：`resolve小悠 (SiaoU)Level(setting, motion, systemReduced)` 不包含 `mascot` 输入。
- `hats.tsx` 包含 `Hat`、`isLateNight` 和 `seasonalHat`，而不是 `cameo.ts`/`occasions.ts`。原因是安装程序（`apps/setup`）通过其 `@nyu` 别名共享 `scenes.tsx` 和 `siaou.css`，无法导入应用的设置或 `@/lib/…`；因此 `scenes.tsx` 只能导入 `小悠 (SiaoU).tsx` 和 `hats.tsx`。`cameo.ts` 和 `occasions.ts` 会重新导出它们，因此 API 保持不变。
- 联系人通过 `knownContacts()` 获取（见上文），打开场景时会等待这些联系人。
- 发送动画在 `Composer.tsx` 中播放（应用没有 `announceSent`）。
- AI 标签（助手设置中的"为近期邮件添加标签"）同样使用小悠 (SiaoU) 的思考动画。

当网页邮件端的场景发生变化时，请复制 `Cameos.tsx`、`cameos.css`、`siaou.css` 中的小悠 (SiaoU) 部分以及测试文件，并保留上述差异。测试文件包括：`components/siaou/occasions.test.ts`、`cameo.test.ts`、`level.test.ts`、`小悠 (SiaoU).test.tsx`、`features/mail/siaouOnOpen.test.tsx`、`state/settings.test.ts`、`lib/settingsSync.test.ts`；以及核心联系人测试中的 `known_contact_cards`。
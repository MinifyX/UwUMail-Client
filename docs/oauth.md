# OAuth 登录（Microsoft 和 Google）

Microsoft 不再接受 Outlook.com 和 Microsoft 365 的 IMAP/SMTP 密码登录，Google 则只接受应用专用密码。因此 UUMail 通过服务商的网站完成登录（OAuth 2.0 授权码流程，结合 PKCE 和本地回环重定向）。用户的密码不会经过 UUMail；只有刷新令牌会被存储在操作系统钥匙串中。

每个构建版本都需要在服务商处注册的客户端 ID。它们通过环境变量在编译时写入：

| 变量 | 服务商 |
| --- | --- |
| `UUMAIL_MICROSOFT_CLIENT_ID` | Microsoft，应用 "UUMail-Client"：个人账户（Outlook.com、Hotmail、Live），以及在缺少企业 ID 时的所有账户 |
| `UUMAIL_MICROSOFT_BUSINESS_CLIENT_ID` | Microsoft，应用 "UUMail-Client Business"：Microsoft 365 企业账户（可选） |
| `UUMAIL_GOOGLE_CLIENT_ID` | Google |
| `UUMAIL_GOOGLE_CLIENT_SECRET` | Google（对桌面应用而言不属于机密信息） |

如果未设置这些变量，应用对其他所有邮箱仍可正常使用，但在输入 Microsoft 和 Google 地址时会显示明确的提示信息。在 GitHub Actions 中，请将它们设置为同名的仓库密钥（repository secrets）。

## Microsoft

官方构建使用**两个** Entra 应用注册，因为 Entra 不允许一个注册同时承担两种角色：面向个人 Microsoft 账户开放的应用无法列出 Graph 和 Exchange Web Services 权限（Entra 会在该应用中拒绝保存 `Calendars.ReadWrite`、`Calendars.ReadWrite.Shared`、`Contacts.ReadWrite`、`Contacts.ReadWrite.Shared`、`User.Read` 和 `EWS.AccessAsUser.All`，并提示："One or more of the following permission(s) are currently not supported"）。如果这些权限没有列出，"授予管理员同意"就只覆盖邮件，企业也无法一次性为所有人开放日历、联系人和共享邮箱。

| 应用 | 客户端 ID（仓库密钥） | 使用哪类账户登录 |
| --- | --- | --- |
| **UUMail-Client** | `UUMAIL_MICROSOFT_CLIENT_ID` | 个人账户：outlook.com、hotmail.\*、live.\*、msn.com，以及使用自有域名的个人 Microsoft 账户 |
| **UUMail-Client Business** | `UUMAIL_MICROSOFT_BUSINESS_CLIENT_ID` | Microsoft 365 企业账户（其他所有地址） |

桌面、Android、iOS、CI 和发布工作流都会把这两个 ID 传入构建。

### (a) UUMail-Client（个人和企业账户）

1. 打开 [Microsoft Entra 管理中心](https://entra.microsoft.com) → 应用注册 → 新注册。
2. 名称填写 `UUMail-Client`，支持的账户类型选择 **"任何组织目录中的账户和个人 Microsoft 账户"**（`AzureADandPersonalMicrosoftAccount`）。
3. 身份验证 → 添加平台 → **"移动和桌面应用程序"**，重定向 URI：
   - `http://localhost`：桌面端。该平台允许 localhost 上的任意端口，应用会在登录期间临时监听一个空闲端口。
   - `app.uumail://oauth`：Android 和 iOS 端使用，浏览器通过此链接返回应用（参见 [手机端](#phones)）。
4. 身份验证 → 高级设置 → **允许公共客户端流：是**。
5. API 权限：仅添加 Microsoft Graph 的 `IMAP.AccessAsUser.All`、`SMTP.Send` 和 `offline_access`（新注册可能默认带有 `User.Read`，可保留或删除）。日历、联系人和 EWS **不要**添加，Entra 不会在此保存它们。UUMail 会在登录时通过动态同意按名称请求这些权限，同意页面会在那里显示它们：个人账户会获得邮件、`offline_access`、`Calendars.ReadWrite`、`Contacts.ReadWrite` 和 `User.Read`，不包括 `.Shared` 和 EWS，因为个人账户用不到它们（没有共享邮箱），而且它们可能导致登录失败。
6. 将 **应用程序（客户端）ID** 复制到 `UUMAIL_MICROSOFT_CLIENT_ID`（CI 使用仓库密钥，本地构建使用环境变量）。

### (b) UUMail-Client Business（仅企业账户）

1. 应用注册 → 新注册，名称填写 `UUMail-Client Business`，支持的账户类型选择 **"任何组织目录中的账户（任何 Microsoft Entra ID 租户 - 多租户）"**（`AzureADMultipleOrgs`）。
2. 身份验证 → "移动和桌面应用程序"，重定向 URI 与上面相同：`http://localhost` 和 `app.uumail://oauth`。
3. 身份验证 → 高级设置 → **允许公共客户端流：是**。
4. API 权限 → 添加权限，全部为**委派权限**：
   - **Microsoft Graph**：`IMAP.AccessAsUser.All`、`SMTP.Send`、`offline_access`、`User.Read`、`Calendars.ReadWrite`、`Calendars.ReadWrite.Shared`、`Contacts.ReadWrite`、`Contacts.ReadWrite.Shared`。
   - **Office 365 Exchange Online**（组织使用的 API → "Office 365 Exchange Online"）：`EWS.AccessAsUser.All`。

   在这里 Entra 会全部保存，因此管理员同意（其自有租户中的 API 权限页面，或 UUMail 提供的页面，参见[下文](#who-can-sign-in-and-who-needs-their-it-first)）可一次性覆盖整个企业的邮件、日历、联系人和共享邮箱。
5. 将 **应用程序（客户端）ID** 复制到 `UUMAIL_MICROSOFT_BUSINESS_CLIENT_ID`。

企业账户登录时会请求：`offline_access`、`https://outlook.office.com/IMAP.AccessAsUser.All`、`.../SMTP.Send`、`.../EWS.AccessAsUser.All`，以及 `https://graph.microsoft.com/Calendars.ReadWrite`、`Calendars.ReadWrite.Shared`、`Contacts.ReadWrite`、`Contacts.ReadWrite.Shared`、`User.Read`。请求发往 `organizations` 端点（`login.microsoftonline.com/organizations/oauth2/v2.0/...`）。

两种应用都不需要客户端密钥，它们都是公共客户端。客户端 ID 本身也不属于机密信息，它们会被编译进每个构建版本中。
### 哪个账户使用哪个应用

- **Microsoft 自有的个人域名**（outlook.com、hotmail.\*、live.\*、msn.com 等）始终使用 UUMail-Client 登录。
- **其他所有地址**使用 UUMail-Client Business 登录。在打开浏览器之前，UUMail 会先向 Entra 查询该域名是否属于企业目录（`login.microsoftonline.com/<domain>/v2.0/.well-known/openid-configuration`，不属于时返回 `400 invalid_tenant`）。若不属于，则它是拥有自有域名的个人 Microsoft 账户，企业应用会拒绝它：此时直接使用 UUMail-Client。如果无法完成查询，则尝试企业应用。
- **回退机制**：如果 Microsoft 仍然以企业登录的方式拒绝了个人账户——即返回 `AADSTS500200`（"is a personal Microsoft account …"）、`AADSTS50020`（"from identity provider 'live.com' does not exist in tenant"）、`AADSTS700016`（应用在目录 "Microsoft Accounts" 中"未找到"）、`AADSTS50034`/`AADSTS90072`（目录中没有该用户），或 `unauthorized_client` 的"未对消费者启用"——UUMail 会改用 UUMail-Client 和个人权限范围重新发起一次登录。Microsoft 大多数情况下会在其自己的错误页面上显示这些错误，而不是将其返回给应用，这也是为什么要先做目录查询。
- **未设置 `UUMAIL_MICROSOFT_BUSINESS_CLIENT_ID` 的构建**（本地构建、fork）会对所有账户（包括企业账户）都使用 UUMail-Client，与引入两个应用之前完全一致。

刷新令牌只能配合签发它的应用使用。因此，UUMail 会在钥匙串中每个刷新令牌旁边记录它所属的应用（`"microsoft_app": "business"`；没有该字段的密钥属于 UUMail-Client），并且每次刷新——用于 IMAP、SMTP 和 Autodiscover 的邮件令牌，以及 Graph 令牌——都会发往对应的应用。共享邮箱使用其所属账户的登录信息，并随之使用该账户的应用。

**在 0.8.0-beta.2 之前添加的企业账户**将继续使用 UUMail-Client，其邮件仍可正常工作。其日历和联系人可能会显示"重新登录以查看日历和联系人"；点击"重新登录"按钮会使用 UUMail-Client Business 登录，并将账户切换过去。只有新登录成功后才会替换旧登录：如果取消或被拒绝，则保持原样。

### Microsoft 365 与 Exchange Online <a id="microsoft-365-and-exchange-online"></a>

企业邮箱不会叫 `outlook.com`，因此 UUMail 会向 Entra ID 查询某个域名是否属于某个租户：每个已验证的域名都会在 `login.microsoftonline.com/<domain>/v2.0/.well-known/openid-configuration` 下提供 OpenID 配置，其他域名则返回错误。Autodiscover v2 在这里帮不上忙，因为它已不再为 IMAP 和 SMTP 提供应答。当 MX 记录指明某个服务商时，以 MX 为准，这样只把 Entra 用于登录的企业仍能使用其真实的邮件主机；如果 Microsoft 365 前面有垃圾邮件过滤器，MX 会被隐藏，此时仍然是租户查询能找到它们。识别出的邮箱会使用 Exchange Online 的固定主机：`outlook.office365.com:993` 和 `smtp.office365.com:587`。

如果结果有误——例如混合部署、本地 Exchange，或域名的 autoconfig 文件指向别处——设置对话框可以手动在 Microsoft 与密码之间切换，两个方向都支持。

有两项租户设置决定了这一切能否正常工作，而且它们都不归我们更改。IMAP 按邮箱设置（`Set-CASMailbox -Identity <address> -ImapEnabled $true`）；SMTP 提交则按邮箱和租户设置（`Set-CASMailbox -Identity <address> -SmtpClientAuthenticationDisabled $false`，`Set-TransportConfig -SmtpClientAuthenticationDisabled $false`）。Entra 的安全默认值会自动关闭 SMTP 提交。UUMail 能识别这两种拒绝，并告诉管理员需要执行哪条命令，而不是归咎于密码。

用于 SMTP 提交的基本身份验证正在逐步淘汰：自 2026 年 12 月底起，现有租户默认禁用；此后创建的租户则不可用；移除日期将于 2027 年下半年公布。OAuth 不受影响，IMAP 本身也不会被淘汰。
### 共享邮箱 <a id="shared-mailboxes"></a>

共享邮箱没有自己的登录方式。拥有其**完全访问权限**的人以自己的身份登录，其令牌通过 XOAUTH2 打开该共享地址（XOAUTH2 用户名为共享地址，令牌属于该用户本人）。UUMail 会将共享邮箱显示在能打开它的 Microsoft 365 账户之下，拥有自己的文件夹、计数、通知，以及在统一收件箱中的位置，与其他任何邮箱完全一样。从共享邮箱发出的邮件以其自身地址发送，这要求 Exchange 中该用户已被授予"代表发送"（Send As）权限。共享邮箱本身不保存任何机密：它使用所属账户的登录信息。

**自动发现。** 完成 Microsoft 365 登录后，每次启动（至多每天一次）以及点击"重新搜索"时，UUMail 都会向 Exchange Autodiscover 询问该用户拥有哪些共享邮箱：向 `https://outlook.office365.com/autodiscover/autodiscover.xml` 发送一次 `POST`，请求架构为 `http://schemas.microsoft.com/exchange/autodiscover/outlook/requestschema/2006`，传入该用户的地址，响应架构为 `.../outlook/responseschema/2006a`，并以 `Bearer` 方式携带该用户的访问令牌。响应会以 `<AlternativeMailbox>` 条目列出这些邮箱：

- `Delegate`：用户拥有完全访问权限的共享邮箱及其他人的邮箱。这些会被添加。
- `Archive`：用户自己的在线存档。不添加，因为 IMAP 无法打开它。
- `TeamMailbox`：SharePoint 网站邮箱，已被 Microsoft 淘汰，无法通过 IMAP 访问。不添加。

Autodiscover 只会列出授予完全访问权限时保持了**自动映射（automapping）**的邮箱，而这是默认设置（`Add-MailboxPermission -Identity team@company.example -User alex@company.example -AccessRights FullAccess -AutoMapping $true`）。使用 `-AutoMapping $false` 授予的邮箱对所有邮件客户端都不可见，只能通过地址手动添加。

该请求需要 **Office 365 Exchange Online** 的委派权限 **`EWS.AccessAsUser.All`**（见 [UUMail-Client Business](#b-uumail-client-business-company-accounts-only) 第 4 步）；应用以 `https://outlook.office.com/EWS.AccessAsUser.All` 的形式请求它，与 IMAP 位于同一资源下，因此 IMAP 令牌也带有该权限。在 UUMail 开始请求此权限之前完成的登录会收到 `401`/`403`：搜索不到任何邮箱，邮件功能照常工作，而账户设置会显示"重新登录以自动查找共享邮箱"，并附带一个按钮。个人 Microsoft 账户（outlook.com、hotmail、消费者租户）没有共享邮箱，因此从不发起此请求。

POX 形式的 Autodiscover 属于 EWS，而 Microsoft 正在 Exchange Online 中淘汰 EWS。无论它返回什么（错误、重定向或空结果），都视为"未找到"；通过地址添加依然可用。

**按地址添加。** "添加共享邮箱"（账户设置中，或侧边栏中该账户的菜单）接受一个地址，使用该账户的登录信息通过 IMAP 登录进行验证，并将其添加到该账户之下。

**删除。** 手动删除的共享邮箱会被记住，下次搜索不会将其再次添加；随时都可以通过地址重新添加。删除账户时会询问是否同时删除其共享邮箱（默认选项为是）；保留的共享邮箱会成为独立邮箱，并带有一份登录信息副本。

**0.8 之前的版本。** 以独立邮箱形式添加的共享邮箱（设置对话框中的"以…登录"，仍然可用）一旦 UUMail 得知打开它们的是哪个人的登录信息，就会自动移到该人的账户之下，并保留其邮件、文件夹和设置：下一个令牌会提供该信息（Microsoft 访问令牌中的 `upn`），或者下次搜索会将其列出。

### 日历与联系人 <a id="calendars-and-contacts"></a>

Microsoft 登录的日历和联系人来自 Microsoft Graph v1.0（`graph.microsoft.com`）：用户自己的日历以及他人共享的日历，事件通过 `calendarView` 读取并展开循环事件，联系人文件夹及其中的联系人均可读写。共享邮箱使用 `/users/<address>/…` 路径，并使用其所属账户的 Graph 令牌；这需要 `Calendars.ReadWrite.Shared` 和 `Contacts.ReadWrite.Shared` 权限，以及该用户在 Exchange 中对该邮箱的访问权限。

Graph 接收的事件时间使用 Windows 时区名称（如 `W. Europe Standard Time`），它始终采用这种格式；表中没有对应名称的 IANA 时区会映射到具有相同冬令时和夏令时偏移的 Windows 时区，因此循环事件的时刻得以保持。没有对应时区的时间以 UTC 写入：定时事件写入其准确的时刻，全天事件写入其所在日期的 UTC 零点。全天事件始终保留其日期，对位于 UTC 以东或以西的用户同样如此。

Microsoft 为每种资源分发一个访问令牌：登录时一次性请求全部权限范围（邮件、EWS 和 Graph），授权码兑换为邮件令牌，而存储的刷新令牌会在打开日历或联系人时换取一个单独的 Graph 令牌。Microsoft 可能会在刷新时返回新的刷新令牌；UUMail 始终保留最新的那个。

在 UUMail 请求日历和联系人权限之前添加的邮箱，其刷新令牌不包含这些权限。邮件功能照常工作；日历、联系人和邮箱设置会显示"重新登录以查看日历和联系人"，并附带一个再次执行登录的按钮。曾通过管理员同意为所有人授权 UUMail 的企业，需要为新权限再次授权一次（使用下文同样的 `adminconsent` 页面）；在此之前 UUMail 会提示需要管理员同意，邮件功能仍然可用。
### 谁可以登录，谁需要先请求 IT 部门

个人 Microsoft 账户在存在客户端 ID 后即可使用。企业邮箱则是另一回事，值得讲清楚原因。

自 2020 年 11 月起，每当多租户应用请求的权限超出登录和读取个人资料的范围，且其发布者未经验证时，Entra 会将决定权交给管理员。邮箱访问正属于这一类。该限制在每个租户中默认开启，因此登录的人看到的是 "AADSTS90094: needs permission ... that only an admin can grant"，而不是授权同意页面。

发布者验证可以解除这一限制，但它需要一个作为合作伙伴全球账户的已验证 Microsoft AI Cloud Partner Program 账户、一个注册在工作或学校租户中的应用（用个人 Microsoft 账户注册的应用永远无法通过验证），以及一个经过 DNS 验证的发布者域名。UUMail 一个都没有，而且也不打算有：它是一个业余项目，而不是一家公司。

因此 UUMail 采取次优方案。在 Microsoft 登录被拒绝后，它会提供管理员页面，管理员可为整个公司允许该应用，地址为 `login.microsoftonline.com/<domain>/v2.0/adminconsent?client_id=<id>&scope=<all of the above>&redirect_uri=http://localhost`，使用 UUMail-Client Business 的客户端 ID（在没有该应用的构建中则使用 UUMail-Client）。该企业应用会自行列出所有权限，因此普通的管理员同意页面同样可用；列明了权限范围的 v2 页面对两个应用都有效。链接可直接发送给管理租户的人。点击 "Accept" 后，浏览器会跳转到一个空白的 `localhost` 页面；此时同意已经完成。在那里点一次，该公司的所有人即可登录。Thunderbird 也要求其用户通过支持文章手动完成同样的操作。

完全关闭用户同意的租户始终需要管理员这一步，无论应用经过多么充分的验证。这一点不在我们能解决的范围内。

### 手机 <a id="phones"></a>

手机在浏览器位于前台时会暂停 UUMail，因此没有任何东西能在回环端口上应答。在 Android 和 iOS 上，引擎会被告知 `Engine::use_oauth_app_link("app.uumail://oauth")`，Microsoft 则改为将浏览器重定向到那里：

- **Android**：`AndroidManifest.xml` 为 `app.uumail://oauth` 设置了 intent filter；`Launch.kt` 将 URL 传递给 `Engine::finish_sign_in`。
- **iOS**：`Info.ios.plist` 注册了 URL scheme `app.uumail`（`CFBundleURLTypes`）；Safari 会询问一次是否打开 UUMail，而 `ios.rs` 会将打开的 URL（`RunEvent::Opened`）交给 `Engine::finish_sign_in`。

`finish_sign_in` 只接受这个链接，并将其交给正在等待的登录流程。登录流程会检查 `state` 并使用 PKCE，因此伪造的链接无法完成登录；它会被忽略，登录流程继续等待自己的链接，这与桌面端的回环监听器忽略 `state` 不正确的请求一样。

个人账户和 Microsoft 365 在手机上的工作方式相同，包括在企业登录被拒绝后的管理员同意页面。

Google 的桌面客户端只接受回环重定向，从不接受应用链接，因此即使在手机上 Google 也保留回环（`oauth::takes_app_link`）。在 Android 上，只要 UUMail 在浏览器后面继续运行，这就能工作；iOS 通常会过早暂停应用，因此在 iPhone 上添加 Gmail 最好使用应用专用密码。

## Google

1. [Google Cloud 控制台](https://console.cloud.google.com) → 项目选择器 → **新建项目**（或选择已有项目）。
2. **API 和服务 → 库**：搜索 **Google Calendar API** → **启用**。返回库，搜索 **People API** → **启用**。若未启用这两项，邮件仍可用，但日历和联系人会回复 "API not enabled"，UUMail 会将其作为提示指向本页。
3. **Google Auth Platform**（原 *API 和服务 → OAuth 同意屏幕*）→ **开始**：应用名称、支持邮箱、受众选择 **外部**、联系邮箱，同意条款，**创建**。
4. **Google Auth Platform → 数据访问 → 添加或移除范围**。勾选，或在 *手动添加范围* 中粘贴：
   - `https://mail.google.com/`
   - `https://www.googleapis.com/auth/calendar`
   - `https://www.googleapis.com/auth/contacts`

   → **更新** → **保存**。
5. **Google Auth Platform → 受众 → 测试用户 → 添加用户**：应用处于*测试*状态时，所有可能登录的 Google 地址。
6. **Google Auth Platform → 客户端 → 创建客户端 → 桌面应用**，命名后 → **创建**。
7. 将客户端 ID 和密钥分别填入 `UUMAIL_GOOGLE_CLIENT_ID` 和 `UUMAIL_GOOGLE_CLIENT_SECRET`。

应用处于*测试*状态时，只有最多 100 个列出的测试用户可以登录，而且 Google 会让他们的刷新令牌在七天后过期，之后必须重新登录该邮箱。`https://mail.google.com/` 是受限范围：要向所有人发布应用，需要通过 Google 的验证（包括安全评估）；日历和联系人范围属于"敏感"范围，同样需要（较轻量的）验证。在此之前，Gmail 用户可以使用[应用专用密码](https://support.google.com/accounts/answer/185833)和常规密码流程添加邮箱。

Google 为所有内容只提供一个令牌。日历来自 Calendar API v3（循环事件通过 `singleEvents=true` 展开，联系人中的"生日"日历被排除，因为 UUMail 自己会生成）；联系人来自 People API，作为一个通讯录（"Contacts"；联系人标签不是独立的通讯录）。在请求日历和联系人权限之前添加的 Gmail 账户，会收到与 Microsoft 账户相同的"重新登录"提示。
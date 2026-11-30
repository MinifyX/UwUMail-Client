# UUMail 隐私政策

*最后更新：2026-10-07* · [Deutsche Fassung weiter unten](#datenschutzerklärung-für-uumail)

UUMail 是一款开源的邮件、日历和联系人应用，适用于 Windows、macOS、Linux、Android、iPhone 和 iPad，由 Lorin（LeisureLinux）作为业余项目开发。本政策涵盖 UUMail 应用本身，不涵盖您连接的邮件服务器、AI 服务提供商或其他服务；这些服务适用其各自的隐私政策。

## 简要说明

- **开发者不会收到您的任何数据。** UUMail 没有与开发者相关的账户，没有遥测、没有分析、没有崩溃报告、没有广告，也没有任何追踪。
- 您的邮件、联系人、日历和设置都**存储在您的设备上**。应用只与您设置的服务以及下列少数服务通信，且每项都有明确的用途。
- 源代码公开于 <https://github.com/LeisureLinux/UUMail-Client>，因此此处的每一项声明都可以核实。

## 存储在您设备上的数据

- **邮箱数据**存放在应用私有数据文件夹中的本地数据库里：账户设置、文件夹、邮件（邮件头，以及您选择的离线保存期限内的正文，默认 90 天）、联系人、日历、签名、已屏蔽的发件人、您的标签及您为其提供的示例，以及 AI 助手设置和用量计数器。您打开的附件和发件人头像也缓存在同一文件夹中。
- **密码、登录令牌**（Microsoft、Google）以及 **AI 服务提供商的 API 密钥**保存在系统的安全存储中：macOS 和 iOS 上为钥匙串，Windows 上为凭据管理器，Linux 上为 Secret Service 密钥环，Android 上则使用由 Android Keystore 持有的密钥加密。它们绝不会写入数据库或日志。
- **显示偏好**（主题、字体、布局等类似设置）保存在应用的本地 Web 存储中。
- 在应用中**删除邮箱**会删除其存储的邮件、缓存的附件以及保存的密码或令牌。在桌面端，卸载 UUMail 时安装程序会提供删除所有邮件、设置和已保存密码的选项；在手机上，卸载应用即会删除其数据。

## 网络连接

UUMail 会连接到：

- **您的邮件服务商**：您所添加账户的 IMAP、SMTP、JMAP、CalDAV 和 CardDAV 服务器。对于您使用 Microsoft 或 Google 登录的账户，其登录页面和 API（Microsoft Graph 和 Exchange Online；Google Gmail、Calendar 和 People）用于读取和更改您的邮件、日历、联系人及联系人照片。
- **账户设置查询**，仅在您添加账户时进行：您邮件域名的配置文件（按惯例，域名的 autoconfig 文件会接收您的邮箱地址）、Mozilla 的 Thunderbird 服务商数据库（autoconfig.thunderbird.net，仅接收域名）、Microsoft 针对该域名的登录发现、DNS 记录（MX、SRV），以及该域名常用的服务器名称。
- **发件人头像**（可在设置中开关，默认开启）：如果您的某个账户位于 UUMail 服务器上，则会向该服务器请求发件人地址的头像。否则，仅针对企业发件人，UUMail 会查询该域名的 BIMI 标志（DNS）以及该域名网站的图标。只会联系域名（绝不会联系地址），每个域名一次，结果缓存 30 天，因此发件人无法得知您阅读了哪些邮件。邮件服务商的地址（如 Gmail 或 GMX）永远不会通过此方式获得头像。
- **邮件中的远程图片**默认被屏蔽，只有在您允许时才会加载。随后，它们由您的 UUMail 服务器（针对其账户）或应用获取；如果您设置了隐私代理，则通过该代理获取，绝不会由邮件视图直接获取。隐私代理同样用于发件人头像。
- **退订**：仅当您点击"退订"时，才会发送一键退订请求。
- **设置同步**（可选）：如果您选择某个 UUMail 账户作为同步账户，部分设置和您的签名会存储在该 UUMail 服务器上，以便在您的其他设备上同步。
- **更新**：从 GitHub 下载的桌面版和 Android 版会检查 `raw.githubusercontent.com/LeisureLinux/UUMail-Client` 是否有新版本（启动后不久，以及每六小时一次），并从 GitHub 下载经过签名的更新。此功能可以关闭。从 App Store 安装的应用由 App Store 更新，不进行此类检查。
- **Android 上的推送**（可选）：对于支持该功能的 JMAP 服务器，您的邮件服务器会通过您在设备上选择的 UnifiedPush 分发器发送经过加密的变更通知。
- **AI 费用估算**，仅在设置了 AI 服务提供商并显示费用时进行：公开的价格列表（GitHub 上的 LiteLLM 列表、OpenRouter 的模型列表）以及欧洲中央银行的汇率。这些请求不包含任何个人数据。

与任何网络请求一样，这些连接会向所联系的服务器暴露您的 IP 地址。

## 图片中的文字识别

为了在图片中查找日程（例如邮件中的海报），文字会通过操作系统自带的引擎在您的设备上识别：macOS 和 iOS 使用 Apple Vision，Windows 使用 Windows OCR，Android 使用 Google 的 ML Kit（通过 Google Play 服务，它会下载识别模型；识别本身在设备上运行）。对于 UUMail 服务器上的账户，则由该服务器读取图片。Linux 上不提供此功能。
## AI 助手（可选）

在你设置服务提供商之前，AI 助手**保持关闭**。在首次请求发往某个提供商之前，UUMail 会就该提供商征求你的同意；你可以随时在 设置 → AI 助手 中撤回。

- **请求发往何处**：对于位于 UUMail 服务器上且该服务器配有助手的账户，请求发往该服务器，由其管理员选定的提供商（或你在该服务器上自行设置的提供商）处理。对于所有其他账户，请求从你的设备直接发往你添加的提供商：OpenAI、Anthropic、Google Gemini、Mistral、OpenRouter，或你自己电脑或网络中的模型（Ollama 或其他兼容 OpenAI 的服务器）。如果你让 UUMail 服务器为你的其他邮箱处理 AI，那么每次请求都会将所需的邮件内容发送到该服务器。
- **发送的内容**：仅限你所使用功能所需的部分，并经过裁剪；不包括附件、图片或其他邮件：
  - *撰写、改写、翻译*：你的指令、草稿、主题、你正在回复的邮件、你的姓名、地址和日期。
  - *摘要*：邮件或会话中至多 20 封邮件的正文、主题、日期、姓名和地址。
  - *垃圾邮件检查*：邮件的正文、主题、链接和标头行，以及身份验证结果等事实信息。
  - *日程*：邮件正文，以及从其图片中识别出的文字（不包括图片本身）。
  - *标签*：邮件开头部分，以及你的标签名称和描述。*自动标签*（默认关闭）会在后台为新邮件执行此操作。
- API 密钥保存在系统的安全存储中，且仅发送给其对应的提供商。
- 提供商如何处理数据，取决于其自身的条款和隐私政策。对于不得离开你网络的邮件，请使用本地模型。

## 手机和平板上的权限

- **通知**：用于提醒你新邮件和待办事项。通知在设备上生成。
- **后台活动**：Android 通过后台服务持续检查邮件；iOS 允许应用在后台不定时检查邮件并显示本地通知。iOS 上不使用推送服务。
- **相机**（iOS）：仅当你为联系人或个人资料头像拍照时使用。
- **面容 ID / 生物识别**：用于可选的应用锁。验证由操作系统完成，UUMail 从不接触生物识别数据。

## Apple 与 Google

如果你从 Apple App Store 安装 UUMail，只有当你在设备设置中同意与应用开发者共享数据时，Apple 才可能向开发者提供崩溃报告和使用统计。这是 Apple 的功能，受 Apple 隐私政策约束；UUMail 本身不发送任何内容。

## 儿童

UUMail 是一款通用邮件应用。它并非面向儿童，也不收集任何人的数据。

## 你的权利

开发者不存储关于你的任何个人数据，因此开发者无法提供、更正或删除任何内容。你的数据保存在你的设备上，你可以随时删除；对于你选择的邮件、AI 及其他服务提供商所持有的数据，请直接向它们提出请求。

## 变更与联系方式

本政策的变更会在仓库及本页面上以新的日期发布。

隐私问题与请求：**<privacy@leisurelinux.cc>**。公开问题也可提交至 <https://github.com/LeisureLinux/UUMail-Client/issues>；安全问题请按 <https://github.com/LeisureLinux/UUMail-Client/blob/main/SECURITY.md> 中所述报告。

---

---

# Datenschutzerklärung für UUMail

*Stand: 07.10.2026*

UUMail ist eine quelloffene App für Mail, Kalender und Kontakte für Windows, macOS, Linux, Android, iPhone und
iPad, entwickelt von Lorin (LeisureLinux) als Hobbyprojekt. Diese Erklärung gilt für die App UUMail. Sie gilt nicht für
die Mailserver, KI-Anbieter und anderen Dienste, die du damit verbindest; dafür gelten deren eigene
Datenschutzerklärungen.

## Kurz gesagt

- **Der Entwickler bekommt keine Daten von dir.** Es gibt kein Konto beim Entwickler, keine Telemetrie, keine
  Nutzungsstatistik, keine Absturzberichte, keine Werbung und kein Tracking.
- Deine Mails, Kontakte, Kalender und Einstellungen liegen **auf deinem Gerät**. Die App spricht nur mit den
  Diensten, die du einrichtest, und mit den wenigen unten genannten Diensten, jeweils für den genannten Zweck.
- Der Quellcode ist öffentlich unter <https://github.com/LeisureLinux/UUMail-Client>, jede Aussage hier lässt sich
  also nachprüfen.

## Was auf deinem Gerät gespeichert wird

- **Postfachdaten** in einer lokalen Datenbank im privaten Datenordner der App: Kontoeinstellungen, Ordner, Mails
  (Kopfzeilen und Inhalte innerhalb des Offline-Zeitraums, den du wählst, standardmäßig 90 Tage), Kontakte,
  Kalender, Signaturen, blockierte Absender, deine Labels und die Beispiele, mit denen du sie angelernt hast, sowie
  Einstellungen und Verbrauchszähler des KI-Assistenten. Geöffnete Anhänge und Absenderbilder werden im selben
  Ordner zwischengespeichert.
- **Passwörter, Anmelde-Tokens** (Microsoft, Google) und **API-Schlüssel von KI-Anbietern** liegen im sicheren
  Speicher des Systems: im Schlüsselbund unter macOS und iOS, in der Anmeldeinformationsverwaltung unter Windows,
  im Secret-Service-Schlüsselbund unter Linux und unter Android verschlüsselt mit einem Schlüssel aus dem Android
  Keystore. In der Datenbank oder in Logs stehen sie nie.
- **Darstellungseinstellungen** (Design, Schrift, Layout und Ähnliches) liegen im lokalen Webspeicher der App.
- **Entfernst du ein Postfach** in der App, werden seine gespeicherten Mails, zwischengespeicherten Anhänge und das
  gespeicherte Passwort bzw. Token gelöscht. Auf dem Computer bietet das UUMail-Setup beim Deinstallieren an,
  alle Mails, Einstellungen und gespeicherten Passwörter zu löschen; auf Handys entfernt das Deinstallieren die
  Daten der App.

## Netzwerkverbindungen

UUMail verbindet sich mit:

- **Deinen Mail-Anbietern**: den IMAP-, SMTP-, JMAP-, CalDAV- und CardDAV-Servern der Konten, die du hinzufügst.
  Bei Konten, mit denen du dich bei Microsoft oder Google anmeldest, werden deren Anmeldeseiten und Schnittstellen
  (Microsoft Graph und Exchange Online; Google Gmail, Calendar und People) genutzt, um deine Mails, Kalender,
  Kontakte und Kontaktfotos zu lesen und zu ändern.
- **Abfragen bei der Kontoeinrichtung**, nur während du ein Konto hinzufügst: die Konfigurationsdateien deiner
  Mail-Domain (die Autoconfig-Datei der Domain bekommt, wie üblich, deine Adresse), die Anbieter-Datenbank von
  Mozilla Thunderbird (autoconfig.thunderbird.net, bekommt nur die Domain), Microsofts Anmelde-Erkennung für die
  Domain, DNS-Einträge (MX, SRV) und die üblichen Servernamen der Domain.
- **Absenderbilder** (in den Einstellungen abschaltbar, standardmäßig an): Liegt eines deiner Konten auf einem
  UUMail-Server, wird dieser Server nach dem Bild zur Absenderadresse gefragt. Sonst sucht UUMail, nur bei
  Firmenabsendern, das BIMI-Logo der Domain (DNS) und das Icon der Website der Domain. Kontaktiert wird nur die
  Domain (nie die Adresse), einmal pro Domain, und das Ergebnis wird 30 Tage zwischengespeichert, damit ein
  Absender nicht erkennen kann, welche Mail du liest. Adressen bei Mail-Anbietern (etwa Gmail oder GMX) bekommen
  auf diesem Weg nie ein Bild.
- **Externe Bilder in Mails** sind standardmäßig blockiert und laden erst, wenn du es erlaubst. Dann holt sie dein
  UUMail-Server (für seine Konten) oder die App, über einen Datenschutz-Proxy, falls du einen eingestellt hast,
  nie die Mailansicht selbst. Der Datenschutz-Proxy gilt auch für Absenderbilder.
- **Abmelden von Newslettern**: Abmeldungen per Ein-Klick werden nur gesendet, wenn du auf „Abmelden“ klickst.
- **Einstellungs-Sync** (optional): Wählst du ein UUMail-Konto als Sync-Konto, werden einige Einstellungen und
  deine Signaturen auf diesem UUMail-Server gespeichert, damit sie dir auf andere Geräte folgen.
- **Updates**: Die Versionen für Computer und Android, die von GitHub geladen wurden, fragen
  `raw.githubusercontent.com/LeisureLinux/UUMail-Client` nach neuen Versionen (kurz nach dem Start und alle sechs
  Stunden) und laden signierte Updates von GitHub. Das lässt sich abschalten. Apps aus dem App Store werden über
  den App Store aktualisiert und fragen nicht selbst nach.
- **Push unter Android** (optional): Bei JMAP-Servern, die es unterstützen, schickt dein Mailserver
  verschlüsselte Änderungsmeldungen über den UnifiedPush-Verteiler, den du auf deinem Gerät gewählt hast.
- **KI-Kostenschätzungen**, nur wenn ein KI-Anbieter eingerichtet ist und Kosten angezeigt werden: öffentliche
  Preislisten (die Liste von LiteLLM auf GitHub, die Modellliste von OpenRouter) und die Wechselkurse der
  Europäischen Zentralbank. Dabei werden keine personenbezogenen Daten übertragen.

Wie bei jeder Netzwerkverbindung sieht der jeweilige Server deine IP-Adresse.

## Texterkennung in Bildern

Um Termine in Bildern zu finden (etwa ein Plakat in einer Mail), wird Text auf deinem Gerät mit der Erkennung des
Betriebssystems gelesen: Apple Vision unter macOS und iOS, Windows-Texterkennung unter Windows und Googles ML Kit
unter Android (über die Google-Play-Dienste, die das Erkennungsmodell herunterladen; die Erkennung selbst läuft auf
dem Gerät). Bei Konten auf einem UUMail-Server liest stattdessen dieser Server die Bilder. Unter Linux nicht
verfügbar.

## KI-Assistent (optional)

Der KI-Assistent ist **aus, bis du einen Anbieter einrichtest**. Bevor die erste Anfrage an einen Anbieter geht,
fragt UUMail dich nach deiner Einwilligung für diesen Anbieter; du kannst sie jederzeit unter Einstellungen →
KI-Assistent widerrufen.

- **Wohin Anfragen gehen**: Bei Konten auf einem UUMail-Server mit Assistent an diesen Server, der den Anbieter
  nutzt, den sein Administrator gewählt hat (oder deinen eigenen Anbieter dort). Bei allen anderen Konten direkt von
  deinem Gerät an den Anbieter, den du hinzugefügt hast: OpenAI, Anthropic, Google Gemini, Mistral, OpenRouter
  oder ein Modell auf deinem eigenen Rechner oder in deinem Netz (Ollama oder ein anderer OpenAI-kompatibler
  Server). Lässt du einen UUMail-Server die KI für deine anderen Postfächer übernehmen, wird der nötige
  Mailinhalt bei jeder Anfrage an diesen Server geschickt.
- **Was gesendet wird**, nur für die Funktion, die du nutzt, und gekürzt; keine Anhänge, keine Bilder, keine
  anderen Mails:
  - *Schreiben, Umformulieren, Übersetzen*: deine Anweisung, der Entwurf, der Betreff, die Mail, auf die du
    antwortest, dein Name und deine Adresse sowie das Datum.
  - *Zusammenfassungen*: Text, Betreff, Datum, Namen und Adressen der Mail oder von bis zu 20 Mails eines
    Verlaufs.
  - *Spam-Prüfung*: Text, Betreff, Links und Kopfzeilen der Mail sowie Fakten wie Ergebnisse der
    Absenderprüfung.
  - *Termine*: der Text der Mail und der aus ihren Bildern erkannte Text (nicht die Bilder).
  - *Labels*: der Anfang der Mail sowie Namen und Beschreibungen deiner Labels. *Auto-Labels* (standardmäßig
    aus) tun das im Hintergrund für neue Mails.
- API-Schlüssel bleiben im sicheren Speicher deines Systems und gehen nur an ihren Anbieter.
- Was der Anbieter mit den Daten macht, regeln seine eigenen Bedingungen und seine Datenschutzerklärung. Für Mails,
  die dein Netz nicht verlassen sollen, nutze ein lokales Modell.

## Berechtigungen auf Handys und Tablets

- **Mitteilungen**: um dich über neue Mails und Erinnerungen zu informieren. Sie entstehen auf dem Gerät.
- **Hintergrundaktivität**: Android prüft in einem Hintergrunddienst weiter auf neue Mails; iOS lässt die App ab
  und zu im Hintergrund nach Mails sehen und zeigt lokale Mitteilungen. Unter iOS wird kein Push-Dienst genutzt.
- **Kamera** (iOS): nur wenn du ein Foto für einen Kontakt oder dein Profilbild aufnimmst.
- **Face ID / Biometrie**: für die optionale App-Sperre. Die Prüfung übernimmt das Betriebssystem; UUMail
  bekommt keine biometrischen Daten.

## Apple und Google

Installierst du UUMail aus Apples App Store, kann Apple dem Entwickler Absturzberichte und Nutzungsstatistiken
nur dann bereitstellen, wenn du in den Geräteeinstellungen zugestimmt hast, sie mit App-Entwicklern zu teilen. Das
ist eine Funktion von Apple und unterliegt Apples Datenschutzerklärung; UUMail selbst sendet nichts.

## Kinder

UUMail ist eine allgemeine Mail-App. Sie richtet sich nicht an Kinder und sammelt über niemanden Daten.

## Deine Rechte

Der Entwickler speichert keine personenbezogenen Daten über dich, es gibt also nichts, was er herausgeben,
berichtigen oder löschen könnte. Deine Daten liegen auf deinem Gerät, wo du sie jederzeit löschen kannst, und bei
den Mail-, KI- und sonstigen Anbietern, die du gewählt hast; Anfragen zu den Daten dort richtest du an sie.

## Änderungen und Kontakt

Änderungen dieser Erklärung werden im Repository und auf dieser Seite mit neuem Datum veröffentlicht.

Fragen und Anliegen zum Datenschutz: **<privacy@leisurelinux.cc>**. Öffentliche Fragen gehen auch als Issue unter
<https://github.com/LeisureLinux/UUMail-Client/issues>; Sicherheitsprobleme wie in
<https://github.com/LeisureLinux/UUMail-Client/blob/main/SECURITY.md> beschrieben.

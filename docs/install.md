# 安装 UUMail

[发布页面](https://github.com/LeisureLinux/UUMail-Client/releases)上的每个版本都提供我为各系统构建的下载文件。文件名在各版本之间保持不变，因此 `https://github.com/LeisureLinux/UUMail-Client/releases/latest/download/<file>` 始终会获取最新版本。在 Windows 和 macOS 上，它是同一个带有小悠 (SiaoU) 的小安装程序：一键完成，无需管理员密码，之后还会让 UUMail 保持最新。在 Linux 上，UUMail 以适合你发行版的软件包形式提供。

| 系统 | 文件 | UUMail 的安装位置 |
| --- | --- | --- |
| Windows 10/11 (x64) | `UUMail-windows-x64-setup.exe` | `%LOCALAPPDATA%\Programs\UUMail`（可更改） |
| Windows 11 on ARM | `UUMail-windows-arm64-setup.exe` | `%LOCALAPPDATA%\Programs\UUMail`（可更改） |
| macOS（Intel 与 Apple 芯片） | `UUMail-macos-universal.dmg` | `~/Applications/UUMail.app` |
| Ubuntu / Debian | `UUMail-linux-x64.deb` · ARM：`UUMail-linux-arm64.deb` | `/usr`（对所有用户可用） |
| Fedora / openSUSE | `UUMail-linux-x64.rpm` · ARM：`UUMail-linux-arm64.rpm` | `/usr`（对所有用户可用） |
| Arch Linux | AUR：`yay -S uumail-bin` | `/usr`（对所有用户可用） |
| Linux 便携版 | `UUMail-linux-x64-portable.tar.gz` · ARM：`UUMail-linux-arm64-portable.tar.gz` | 解压到的任意位置 |
| Android | `UUMail-android.apk` | 参见[路线图](roadmap.md)中的 Android 部分 |
| iPhone | `UUMail-ios.ipa` | 仅限侧载（AltStore 或 Sideloadly），参见 [ios.md](ios.md) |
| iPhone、iPad、Mac | TestFlight（App Store 版本） | 目前仅限受邀测试者，参见 [app-store.md](app-store.md) |
| Android | Google Play，内部测试 | 目前仅限受邀测试者，参见 [play-store.md](play-store.md) |

Mac 安装程序是通用版：同一个文件同时适用于 Apple 芯片和 Intel 芯片的 Mac。

不确定你的 Windows 电脑是哪种？设置 → 系统 → 关于，查看"系统类型"："基于 ARM 的处理器"应选择 `arm64` 安装程序，"基于 x64 的处理器"则选择另一个。x64 安装程序也可以通过 Windows 的模拟功能在 ARM 电脑上运行，只是速度较慢；UUMail 会以 x64 版本继续自动更新。要切换版本，只需在其上运行 `arm64` 安装程序：邮件和设置都会保留。

每个版本还会在 `SHA256SUMS.txt` 中列出所有文件的 SHA-256 校验和。要验证下载的文件，请将其与系统输出进行比对：Linux 上运行 `sha256sum <file>`，macOS 上运行 `shasum -a 256 <file>`，Windows 上在 PowerShell 中运行 `Get-FileHash <file>`。

它们旁边的 `UUMail-update-…` 文件是 UUMail 在 Mac 和较旧的 Linux 安装中下载更新时使用的文件（见下文），你无需使用它们。

## 选项

安装程序中的"选项"（Windows、macOS 以及旧版 Linux 安装程序）显示了它还能做什么。所有选项默认关闭，除非你手动开启；下次更新时会记住你的选择。

- **随电脑启动。** UUMail 会在托盘（Windows）、菜单栏（macOS）或后台（Linux）中静默启动。
- **默认邮件应用。** `mailto:` 链接会打开 UUMail。安装程序能做的多少取决于系统：
  - Windows 会在其默认应用页面中询问一次，安装程序会打开该页面。
  - macOS 可能会要求你确认，或者悄悄保留原来的应用。如果邮件仍然打开，请在 邮件 › 设置 › 通用 › 默认电子邮件阅读器 中选择 UUMail。
  - Linux（旧版安装程序）：会在 `~/.config/mimeapps.list` 中并使用 `xdg-mime` 进行设置。拥有自己设置页面的桌面环境也可能在那里显示该选项。
- **桌面快捷方式**（仅限 Windows）和**文件夹**（仅限 Windows；macOS 和 Linux 的用户应用位置是固定的）。安装程序会将其安装的文件夹限制为仅电脑上的其他账户不可访问：只有你、系统和管理员可以进入，即使该文件夹位于你的用户文件夹之外，例如 `C:\` 下的某个位置也是如此。没有相应权限的驱动器（FAT、某些网络共享）无法做到这一点。

## macOS：首次启动

UUMail 没有 Apple 开发者 ID（这需要每年 99 美元，而这是我为自己构建的应用）。两个应用都采用"ad hoc"方式签名，这是 Apple 芯片运行它们所必需的，但没有经过公证。因此 macOS 会在首次运行时阻止安装程序：

1. 打开 `.dmg`，双击 **UUMail Setup**。macOS 会提示它无法检查该应用是否含有恶意软件。点击**完成**（或**好**）。
2. 打开 **系统设置 → 隐私与安全性**，向下滚动，点击"UUMail Setup 已被阻止"旁边的**仍要打开**。使用你的密码或触控 ID 确认。
3. 安装程序随即打开。从此时起，它会将 UUMail 安装到 `~/Applications`。

只有安装程序需要这一步。安装程序自己解压 UUMail，因此已安装的应用不会带有"从互联网下载"的标记，UUMail 自动下载的更新也不会带有该标记。（我已在 GitHub 的 Mac 上验证过这一点；尚未在真实的 Mac 上测试。）

开启自动启动后，macOS 会显示一条提示，说明 UUMail 添加了后台项目（它是位于 `~/Library/LaunchAgents/app.uumail.autostart.plist` 中的 LaunchAgent）。你可以在 系统设置 → 通用 → 登录项 中将其关闭。
## Linux

**Ubuntu、Debian 及其衍生版：** 用软件中心安装 `.deb`，或在终端中执行：

```bash
sudo apt install ./UUMail-linux-x64.deb      # ARM：UUMail-linux-arm64.deb
```

**Fedora、openSUSE：** `sudo dnf install ./UUMail-linux-x64.rpm`（或 `sudo zypper install ./UUMail-linux-x64.rpm`；ARM：`…-arm64.rpm`）。

两种方式都会为电脑上的所有账户安装 UUMail，软件包名为 `uumail`（程序为 `/usr/bin/uumail-desktop`，菜单项显示为 UUMail）。它们会自动更新：当新版本就绪后，"立即重启"会通过 `pkexec` 安装更新，此时会要求输入管理员密码。卸载时使用 `sudo apt remove uumail` 或 `sudo dnf remove uumail`。

**Arch Linux：** `yay -S uumail-bin`（或其他任意 AUR 助手）。该软件包由每个版本的 `.deb` 制作而成。pacman 会保持其更新；UUMail 不会尝试自行更新它。

**便携版：** 将 `UUMail-linux-x64-portable.tar.gz`（ARM：`…-arm64-…`）解压到任意位置，然后启动 `./UUMail/uumail`。它不会安装任何内容，并且此副本永远不会自行更新；你可以随时重新下载最新版本。

**是否使用的是旧版 UUMail 安装程序？** 0.3.0-beta.2 及更早的版本为 Linux 提供了一个安装程序 AppImage，它只为当前用户安装 UUMail，位置在 `~/.local/share/uumail`。该副本仍会像以前一样自动更新：每个版本仍会提供 `UUMail-update-linux-x64.AppImage` 作为安装程序。若要改用软件包，请先卸载旧副本（见下文），然后安装 `.deb` 或 `.rpm`；邮件和设置会保留在原位置。

旧版安装程序会添加一个菜单项、一个图标、`~/.local/bin/uumail`（如果该名称尚未被占用），以及在你选择时添加 `~/.config/autostart/uumail.desktop`。已安装的 UUMail 是解压后的文件，永远不需要 FUSE。安装程序本身是一个 AppImage，通常会通过 FUSE 自行挂载；如果它没有反应或提示需要 FUSE，请在终端中这样启动：

```bash
chmod +x UUMail-update-linux-x64.AppImage
mkdir -p ~/.cache/uumail-setup && chmod 700 ~/.cache/uumail-setup
TMPDIR=~/.cache/uumail-setup ./UUMail-update-linux-x64.AppImage --appimage-extract-and-run
```

`--appimage-extract-and-run` 会先把安装程序解压到临时文件夹中。`TMPDIR` 使其使用你自己的文件夹，而不是共享的 `/tmp`，后者可能会被同一台电脑上的其他账户干扰。

## 更新

UUMail 会在启动后 20 秒检查一次新版本，此后每六小时检查一次，检查的通道为稳定版或测试版（设置 → 更新）。它会静默下载更新，用内置于 UUMail 中的密钥检查其签名，并显示小悠的提示。"立即重启"会马上安装更新；在 Windows 和 macOS 上（以及使用旧版 Linux 安装程序时），否则会在下次启动时安装。`.deb` 或 `.rpm` 会等待"立即重启"，因为它需要管理员密码。

在 macOS 和 Linux 上，只有由安装程序或软件包管理器安装的 UUMail 才会自行更新。从其他位置启动的副本（你拖到的某个文件夹、便携版文件夹、你自己的构建）则需要你自行更新；AUR 软件包也是如此，它由 pacman 更新。

App Store 版本（目前为 TestFlight）没有任何更新器，也没有更新设置：由商店更新（[app-store.md](app-store.md)）。

安装程序绝不会用较旧的 UUMail 替换较新的版本，即使较旧的安装程序带有有效签名。UUMail 本身也只接受签名中写明该版本文件的更新，因此订阅源也无法将旧的更新伪装成新版本。

## 卸载

- **Windows：** 设置 → 应用 → 已安装的应用 → UUMail → 卸载。
- **macOS，以及使用旧版安装程序的 Linux：** 再次打开安装程序（你下载的那个，或任意较新版本的：`UUMail-macos-universal.dmg`，或 Linux 上的 `UUMail-update-linux-x64.AppImage`），点击**选项**，然后点击**卸载 UUMail**。
- **Linux 软件包：** `sudo apt remove uumail`、`sudo dnf remove uumail` 或 `sudo pacman -R uumail-bin`。你的邮件和设置会保留在主文件夹中（`~/.local/share/app.uumail.desktop`）；若要一并删除，请删除该文件夹。

安装程序会询问是否保留你的邮件和设置。若不保留，它还会删除已保存的密码：从 Windows 凭据存储、macOS 登录钥匙串中删除，或在安装了 `secret-tool` 时从 Linux 的 Secret Service 中删除。

在 macOS 上，将 UUMail.app 拖入废纸篓也可以，但会保留自动启动项和你的数据。

## 用于脚本

安装程序也可以在没有窗口的情况下运行：

```bash
UUMail-Setup --silent [--autostart] [--default-mail-app]   # 安装或重新安装
UUMail-Setup --silent --update                             # 更新，绝不降级到旧版本
UUMail-Setup --silent --uninstall [--delete-data]          # 卸载
```

在 Mac 上，程序位于 `UUMail Setup.app/Contents/MacOS/uumail-setup`。[桌面工作流](../.github/workflows/desktop.yml)正是利用这一方式，在 GitHub 的运行器上测试每个 macOS 和 Linux 安装程序（[scripts/desktop-smoke.sh](../scripts/desktop-smoke.sh)；Linux 软件包则有 [scripts/linux-packages-smoke.sh](../scripts/linux-packages-smoke.sh)），而 Windows 的 x64 和 ARM 安装程序则由 [scripts/windows-smoke.ps1](../scripts/windows-smoke.ps1) 测试（x64 版本在 [发布工作流](../.github/workflows/release.yml) 中）。在 Windows 上，安装程序是带窗口的程序：在 PowerShell 中，使用 `Start-Process -Wait` 等待其完成。
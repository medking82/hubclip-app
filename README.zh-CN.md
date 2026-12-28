[English](README.md) | **简体中文**

# HubClip

给共用一个切换式 USB Hub 的两台电脑用的小工具。

- **电视跟着按钮走。** 按一下 Hub 上的按钮，电视就切到当前接着键盘鼠标的那台电脑。
- **两台电脑共用剪贴板。** 在一台复制文字或图片，到另一台粘贴。保留最近 5 到 200 条，可以搜索和固定。

![Ubuntu 上的 HubClip，浅色和深色](docs/images/ubuntu-zh.png)

![Mac 上的 HubClip，浅色和深色](docs/images/mac-zh.png)

## 支持哪些设备

| | |
|---|---|
| 电脑 | 使用 GNOME 的 Ubuntu（在 26.04 上试过），以及 Mac（在 macOS 27.3 上试过，按 14 及以上版本编译）。Windows 版还没做好。 |
| Hub | 只在 UGREEN CM691 上试过。其他 Hub 如果切换方式相同，可以在设置文件里填写它的型号信息。 |
| 电视 | 使用 webOS 的 LG 电视（只试过一台 2025 年的 OLED）。其他电视和电脑显示器还不支持。 |

没有电视也可以只用剪贴板，反过来也行。

## 安装

在 [Releases](https://github.com/medking82/hubclip-app/releases/latest) 下载最新版。装好以后它会自己更新，不想要可以在设置里关掉。

### Ubuntu

1. 下载 `HubClip-x86_64.AppImage`，允许它运行，然后打开：

   ```bash
   chmod +x HubClip-x86_64.AppImage
   ./HubClip-x86_64.AppImage
   ```

2. 打开后就装好了，不需要密码，以后登录时会自动启动。下载的文件可以删掉。

需要 Ubuntu 24.04 或更新的版本，或者带有 GTK 4.14 和 libadwaita 1.5 的其他 GNOME 桌面。想卸载，就在运行 AppImage 时加上 `uninstall`，设置和历史会保留。

### Mac（Apple 芯片）

1. 打开 `HubClip-arm64.dmg`，把 HubClip 拖进“应用程序”。
2. 打开 HubClip。HubClip 没有在 Apple 登记，所以 macOS 会提示无法验证，请点“完成”。
3. 打开“系统设置”里的“隐私与安全性”，往下找到关于 HubClip 的那一行，点“仍要打开”并确认。只需要做这一次。
4. 在 HubClip 的设置里打开“登录时打开”。

想卸载，先退出 HubClip，再把它移到废纸篓。

## 设置

什么都不设置，HubClip 会在每台电脑上各自保存剪贴板历史。其他功能写在 `~/.config/hubclip/config.toml` 里，这个文件需要自己新建。改完要重启 HubClip。

下面的命令按 Ubuntu 写，程序在 `~/.local/bin/hubclip`。Mac 上的程序是 `/Applications/HubClip.app/Contents/MacOS/hubclip-command`。

### 让电视跟着按钮切换

1. 在每台电脑上写：

   ```toml
   [tv]
   host = "tv.local"   # 电视的名称或地址
   hdmi = 2            # 这台电脑接在电视的哪个 HDMI 口
   ```

2. 配对，并在电视上选“允许”：

   ```bash
   hubclip pair
   ```

### 共用剪贴板

1. 在其中一台运行 `hubclip new-clipboard-key`，再把 `~/.config/hubclip/clipboard-key` 复制到另一台的相同位置。请用 `scp` 这类安全的方式，因为拿到这个文件的人就能加入你的剪贴板。
2. 在其中一台的 `config.toml` 里写上另一台的名称：

   ```toml
   [clipboard]
   peer = "pc.local"
   ```

3. 重启两台的 HubClip。没有写 `peer` 的那台会在 TCP 47815 端口等待连接，所以它的防火墙要放行这个端口。

想停止共用，就在 `[clipboard]` 下面写 `sync = false`。

### 需要的权限

- **Mac：** 允许访问本地网络，允许读取你复制的内容。要自动粘贴，macOS 27.3 起需要“系统与 App 保护覆盖”（要选允许所有 App），更早的版本需要“辅助功能”。
- **Ubuntu：** 第一次粘贴时，系统会问是否允许 HubClip 控制键盘。

不给粘贴权限也能用，HubClip 只负责复制，你再自己按粘贴快捷键。

## 使用

| | Ubuntu | Mac |
|---|---|---|
| 打开 | Ctrl+Alt+V | Control-Command-V，或点菜单栏图标 |
| 粘贴 | 回车或双击 | 回车或双击 |
| 直接粘贴前九条 | Ctrl+1 到 9 | Command-1 到 9 |
| 选几条依次粘贴 | 还不支持 | 支持 |

`hubclip status` 显示 Hub 接在哪边、电视正在显示什么。`hubclip show` 把电视切到这台电脑。

## 隐私

- HubClip 没有账号，没有服务器，也不收集使用数据。它只和你的电视、你的另一台电脑通信，检查新版本时会连接 GitHub。
- 两台电脑之间传输的内容是加密的，只有持有你密钥的电脑才能加入。
- **存在硬盘上的历史没有加密。** 文件只有你自己的系统账号能读取。
- 密码管理器标记为私密的内容不会记录。从其他地方复制的密码，会和普通文字一样被记录。

## 更新

HubClip 启动一分钟后检查一次新版本，之后每六小时检查一次。只有带 HubClip 签名的版本才会安装，而且会等到窗口关闭、Hub 一分钟内没有动静时才装。设置、历史和权限都会保留。

## 已知限制

- Windows 版还没做好。
- 复制文件时会跳过，只保留文字和图片。
- 在 Ubuntu 上，登录之后按钮才会带动电视。
- 在 Ubuntu 的终端里可能粘贴不进去，因为终端通常用 Ctrl+Shift+V 粘贴。
- 电视或另一台电脑关着时，画面不会切换。

## 自己编译

先装好 [Rust](https://rustup.rs)。Mac 还需要 Xcode，并先在“终端”里运行一次 `macos/create-signing-identity.sh`，这样重新安装后不用再授权。Ubuntu 需要 Docker，或者 `libgtk-4-dev` 和 `libadwaita-1-dev` 这两个软件包。

```bash
git clone https://github.com/medking82/hubclip-app.git
cd hubclip-app
packaging/install.sh
```

运行 `packaging/uninstall.sh` 可以卸载。自己编译的版本不会自动更新。

## 参与

欢迎在 Issues 里反馈问题和想法。写代码之前请先看 [CONTRIBUTING.md](CONTRIBUTING.md)，工作原理见 [docs/DEVELOPING.md](docs/DEVELOPING.md)（英文）。

## 许可证

仅限 [GPL-3.0](LICENSE)。你可以使用、修改和分享 HubClip；如果把修改过的版本发给别人，就必须以同样的许可证提供源代码。

HubClip 是独立项目，与 UGREEN、LG 及其他厂商没有关联，也未经它们认可。文中提到这些名称，只是为了说明兼容哪些产品。

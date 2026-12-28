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

目前没有现成的安装包，需要自己编译。先装好 [Rust](https://rustup.rs)。Mac 还需要 Xcode；Ubuntu 需要 Docker，或者 `libgtk-4-dev` 和 `libadwaita-1-dev` 这两个软件包。

1. 在每台电脑上下载代码：

   ```bash
   git clone https://github.com/medking82/hubclip-app.git
   cd hubclip-app
   ```

2. 新建 `~/.config/hubclip/config.toml`：

   ```toml
   [tv]
   host = "tv.local"   # 电视的名称或地址
   hdmi = 2            # 这台电脑接在电视的哪个 HDMI 口
   ```

   没有电视的话，在 `hdmi` 下面加一行 `enabled = false`。

3. 如果是 Mac，先在“终端”里运行一次 `macos/create-signing-identity.sh`。它会在你的 Mac 上生成一张 HubClip 专用的签名证书，这样更新后不用重新授权。

4. 编译并安装，以后登录时会自动启动：

   ```bash
   packaging/install.sh
   ```

5. 有电视的话，在每台电脑上配对，并在电视上选“允许”：

   ```bash
   ~/.local/bin/hubclip pair
   ```

运行 `packaging/uninstall.sh` 可以卸载，设置和历史会保留。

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

- HubClip 没有账号，没有服务器，也不收集使用数据。它只和你的电视、你的另一台电脑通信。
- 两台电脑之间传输的内容是加密的，只有持有你密钥的电脑才能加入。
- **存在硬盘上的历史没有加密。** 文件只有你自己的系统账号能读取。
- 密码管理器标记为私密的内容不会记录。从其他地方复制的密码，会和普通文字一样被记录。

## 已知限制

- Windows 版还没做好。
- 复制文件时会跳过，只保留文字和图片。
- 在 Ubuntu 上，登录之后按钮才会带动电视。
- 在 Ubuntu 的终端里可能粘贴不进去，因为终端通常用 Ctrl+Shift+V 粘贴。
- 电视或另一台电脑关着时，画面不会切换。

## 参与

欢迎在 Issues 里反馈问题和想法。写代码之前请先看 [CONTRIBUTING.md](CONTRIBUTING.md)，工作原理见 [docs/DEVELOPING.md](docs/DEVELOPING.md)（英文）。

## 许可证

仅限 [GPL-3.0](LICENSE)。你可以使用、修改和分享 HubClip；如果把修改过的版本发给别人，就必须以同样的许可证提供源代码。

HubClip 是独立项目，与 UGREEN、LG 及其他厂商没有关联，也未经它们认可。文中提到这些名称，只是为了说明兼容哪些产品。

[English](GUIDE.md) | **简体中文** | [回到首页](../README.zh-CN.md)

# HubClip 使用说明

- [打开和粘贴](#打开和粘贴)
- [让电视跟着按钮切换](#让电视跟着按钮切换)
- [让两台电脑共用剪贴板](#让两台电脑共用剪贴板)
- [系统会问你要的权限](#系统会问你要的权限)
- [隐私](#隐私)
- [更新和卸载](#更新和卸载)
- [遇到问题](#遇到问题)
- [支持哪些设备](#支持哪些设备)

## 打开和粘贴

| | Mac | Ubuntu | Windows（测试版） |
|---|---|---|---|
| 打开 | Control+Command+V，或点菜单栏图标 | Ctrl+Alt+V，或点顶栏图标 | Ctrl+Alt+V，或点时钟旁边的图标 |
| 粘贴选中的 | 回车或双击 | 回车或双击 | 回车或双击 |
| 直接粘贴前九条 | Command+1 到 9 | Ctrl+1 到 9 | Ctrl+1 到 9 |
| 选几条依次粘贴 | 支持 | 还不支持 | 支持 |

保留最近 5 到 200 条，条数在设置里改。固定的内容不会被清掉。

Mac 上想让 HubClip 开机后自动运行，请在它的设置里打开“登录时打开”。Ubuntu 会自动这样做，不想要就在设置里关掉“登录时打开”。Windows 在安装时选择，以后也能在设置里改。

![Mac 上的 HubClip，浅色和深色](images/mac-zh.png)

![Ubuntu 上的 HubClip，浅色和深色](images/ubuntu-zh.png)

## 设置之前：打开终端和设置文件

下面两项设置都要用到“终端”和一个设置文件。两台电脑各自有一份设置文件。

1. 打开终端。Mac 在“应用程序”的“实用工具”里，Ubuntu 在应用列表里。
2. 粘贴下面这段并按回车。它会新建设置文件（已有的不会被改动），并用文本编辑器打开。

   Mac：

   ```bash
   mkdir -p ~/.config/hubclip && touch ~/.config/hubclip/config.toml && open -e ~/.config/hubclip/config.toml
   ```

   Ubuntu：

   ```bash
   mkdir -p ~/.config/hubclip && touch ~/.config/hubclip/config.toml && xdg-open ~/.config/hubclip/config.toml
   ```

改完保存，再重启 HubClip 才会生效。Mac 上退出 HubClip 再打开；Ubuntu 上在终端运行 `systemctl --user restart hubclip`。

**Windows** 不用终端。右键点时钟旁边的 HubClip 图标，选“设置…”，再点“打开设置文件夹”。里面没有 `config.toml` 的话，用记事本新建一个，保存类型要选“所有文件”，否则会变成 `config.toml.txt`。重启 HubClip：右键点图标，选“退出 HubClip”，再从开始菜单打开。下面两项功能在 Windows 上都还没有实测。

## 让电视跟着按钮切换

两台电脑都要做一遍。

1. 在设置文件里加上这几行，把电视的名称或 IP 地址、这台电脑接的 HDMI 口换成你自己的。IP 地址可以在电视的网络设置里找到。

   ```toml
   [tv]
   host = "tv.local"   # 电视的名称或 IP 地址
   hdmi = 2            # 这台电脑接在电视的哪个 HDMI 口
   ```

2. 打开电视，在终端运行下面的命令，然后在电视上选“允许”。

   Mac：

   ```bash
   /Applications/HubClip.app/Contents/MacOS/hubclip-command pair
   ```

   Ubuntu：

   ```bash
   ~/.local/bin/hubclip pair
   ```

   Windows：重启 HubClip，打开设置，在“电视”里点“重新配对”。

3. 重启 HubClip，再按 Hub 上的按钮试试。

## 让两台电脑共用剪贴板

两台电脑靠同一个密钥文件互相认出对方。**拿到这个文件的人就能加入你的剪贴板**，所以不要用邮件或聊天软件传它。

1. 在其中一台的终端运行下面的命令，生成密钥文件 `~/.config/hubclip/clipboard-key`。

   Mac：

   ```bash
   /Applications/HubClip.app/Contents/MacOS/hubclip-command new-clipboard-key
   ```

   Ubuntu：

   ```bash
   ~/.local/bin/hubclip new-clipboard-key
   ```

   Windows 版还不能生成密钥，请在 Mac 或 Ubuntu 那台上做这一步。

2. 把这个文件复制到另一台电脑的相同位置，可以用 U 盘或 `scp`。用 U 盘的话，复制完把 U 盘上的那份删掉。`.config` 是隐藏文件夹：在 Mac 的“访达”里按 Command+Shift+. 显示，在 Ubuntu 的“文件”里按 Ctrl+H。在 Windows 上，这个文件要放进设置文件夹 `%APPDATA%\HubClip`。
3. 只在其中一台的设置文件里加上另一台的名称或 IP 地址：

   ```toml
   [clipboard]
   peer = "pc.local"
   ```

4. 重启两台的 HubClip，在一台复制，到另一台粘贴试试。

没有写 `peer` 的那台负责等待连接。它如果开着防火墙，要放行 TCP 47815 端口。

想停止共用，就在 `[clipboard]` 下面写 `sync = false`。

## 系统会问你要的权限

- **Mac：** 允许访问本地网络，允许读取你复制的内容。想让 HubClip 替你粘贴，macOS 27.3 起需要“系统与 App 保护覆盖”（要选允许所有 App），更早的版本需要“辅助功能”。
- **Ubuntu：** 第一次粘贴时，系统会问是否允许 HubClip 控制键盘。
- **Windows：** 粘贴不需要额外权限。

不给粘贴权限也能用：HubClip 只负责复制，你再自己按粘贴快捷键。

## 隐私

- HubClip 没有账号，没有服务器，也不收集使用数据。它只和你的电视、你的另一台电脑通信，检查新版本时会连接 GitHub。
- 两台电脑之间传输的内容是加密的，只有持有你密钥的电脑才能加入。
- **存在硬盘上的历史没有加密。** 文件只有你自己的系统账号能读取。
- 密码管理器标记为私密的内容不会记录。从其他地方复制的密码，会和普通文字一样被记录。

## 更新和卸载

HubClip 会自己检查并安装新版本，只在你没有使用它时安装。只有带 HubClip 签名的版本才会装上。设置、历史和权限都会保留。不想自动更新，可以在设置里关掉。

卸载：

- **Mac：** 退出 HubClip，再把它移到废纸篓。
- **Ubuntu：** 在终端里进入安装文件所在的文件夹（通常是“下载”），运行 `./HubClip-x86_64.AppImage uninstall`。安装文件已经删掉的话，重新下载一次。
- **Windows：** 打开“设置”里的“应用”，在“安装的应用”中卸载 HubClip。它会问你要不要一起删除设置和历史。

Mac 和 Ubuntu 上的设置和历史会留在电脑上。

## 遇到问题

### Ubuntu 打不开下载的文件

在终端里进入下载文件夹，运行：

```bash
chmod +x HubClip-x86_64.AppImage
./HubClip-x86_64.AppImage
```

如果提示缺少 GTK 或 libadwaita，说明系统太旧，需要 Ubuntu 24.04 或更新的版本。

### Windows 拦下安装程序

HubClip 的 Windows 安装程序还没有签名，所以 Windows 不知道它是谁做的。只有从 [HubClip 发布页](https://github.com/medking82/hubclip-app/releases/latest)下载的文件才继续安装。

- **浏览器不让保存：** 打开下载列表，选择保留这个文件。
- **提示“Windows 已保护你的电脑”：** 点“更多信息”，再点“仍要运行”。
- **被“智能应用控制”拦下：** 它不能单独放行一个应用，所以这台电脑暂时装不了 HubClip。

### 按了按钮，电视没有切

- 电视或要切过去的那台电脑关着时，画面不会切换。
- Ubuntu 要先登录，按钮才会带动电视。
- 在终端运行 `hubclip status`，可以看 Hub 接在哪边、电视正在显示什么。命令的完整路径和上面配对时一样，把 `pair` 换成 `status`。换成 `show` 会把电视切到这台电脑。

### 有些内容没有出现，或粘贴不进去

- 复制文件时会跳过，只保留文字和图片。
- 在 Ubuntu 的终端里可能粘贴不进去，因为终端通常用 Ctrl+Shift+V 粘贴。
- 在 Windows 上，HubClip 不能粘贴到以管理员身份运行的程序里。

## 支持哪些设备

| | |
|---|---|
| Mac | Apple 芯片，macOS 14 及以上。只在 macOS 27.3 上试过。 |
| Linux | Ubuntu 24.04 及以上。只在 26.04 上试过。其他 GNOME 桌面需要 GTK 4.14 和 libadwaita 1.5。 |
| Windows | 测试版。64 位 Windows 11，只在一台笔记本上试过，没有接 Hub、电视或另一台电脑。 |
| Hub | 只在 UGREEN CM691 上试过。切换方式相同的其他 Hub 也许能用，要在设置文件里填写型号信息，见[开发文档](DEVELOPING.md#other-hubs)（英文）。 |
| 电视 | 使用 webOS 的 LG 电视，只试过一台 2025 年的 OLED。其他电视和电脑显示器还不支持。 |

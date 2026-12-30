[English](README.md) | **简体中文**

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-zh-dark.webp">
  <img src="docs/images/hero-zh-light.webp" alt="HubClip：按一下 Hub，电视也跟着切。两台电脑共用一套键盘、鼠标和电视，在一台复制，到另一台粘贴。">
</picture></p>

# HubClip

两台电脑共用一套键盘鼠标时，按一下 USB Hub 上的按钮，电视画面也跟着切过去。在一台复制文字或图片，到另一台就能粘贴。

<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-arm64.dmg"><img src="docs/images/download-mac-zh.png" height="48" alt="下载 Mac 版"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x86_64.AppImage"><img src="docs/images/download-ubuntu-zh.png" height="48" alt="下载 Ubuntu 版"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x64-Setup.exe"><img src="docs/images/download-windows-zh.png" height="48" alt="下载 Windows 测试版"></a>

免费，不用注册，以后会自动更新。Windows 版还是测试版，[试过什么、没试过什么](#支持什么)都写在下面。

## 按一下，全部换过去

<p><picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/flow-zh-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/flow-zh-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/flow-zh-dark-moving.webp">
  <img src="docs/images/flow-zh-light-moving.webp" alt="动画：按一下 Hub 按钮，键盘和鼠标从电脑 A 换到电脑 B，电视随后自动切到电脑 B">
</picture></p>

- 只有按 Hub 的按钮才会切电视。开机、插拔线和唤醒电脑都不会。
- HubClip 只看 USB 设备的变化，不向 Hub 发送任何指令。

## 一台复制，另一台粘贴

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/share-zh-dark.webp">
  <img src="docs/images/share-zh-light.webp" alt="在 PC 上复制一张图片，内容加密直连到 Mac，在 Mac 的 HubClip 面板里就能找到并粘贴">
</picture></p>

装好就能用：照常复制，再按 **Control+Command+V**（Mac）或 **Ctrl+Alt+V**（Ubuntu 和 Windows），就能找回之前复制过的文字和图片。

最多保留最近 200 条。目前支持文字和图片，还不支持文件。

也可以[在终端里用命令](docs/GUIDE.zh-CN.md#在终端里使用)复制和粘贴，[没有桌面的 Ubuntu](docs/GUIDE.zh-CN.md#没有桌面的-ubuntu) 也能用。Claude、Codex、Cursor 等 AI 工具可以通过 [MCP](docs/GUIDE.zh-CN.md#让-ai-工具使用剪贴板) 使用剪贴板。

## 几步设置好

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/setup-zh-dark.webp">
  <img src="docs/images/setup-zh-light.webp" alt="设置向导的四步：找到电视、认识 Hub 按钮、用 6 位数字连上另一台、开始用">
</picture></p>

第一次打开时，设置向导会自己出现，以后也能从 HubClip 的设置里再打开。只想用剪贴板的话，不用设置。[详细说明](docs/GUIDE.zh-CN.md#用设置向导设置)

## 性能

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/perf-zh-dark.webp">
  <img src="docs/images/perf-zh-light.webp" alt="性能图。从电脑收到 Hub 的信号到电视回应的中位时间：Mac 0.28 秒，45 次；Ubuntu 0.39 秒，19 次；Windows 测试版 0.21 秒，14 次。下面还有下载大小、内存、CPU 和同步时间。">
</picture></p>

78 次真实切换里，73 次在半秒内得到电视回应，最慢的一次是 1.3 秒。

<details>
<summary>怎么测的</summary>

- **切换：** 时间取自 HubClip 的日志，从电脑收到第一个 USB 变化算起，到电视回应切换命令为止。按下按钮到电脑收到信号的时间、电视自己黑屏的时间，都没有算进去。设备是一台 LG 电视和一个 UGREEN CM691，版本是 0.4.0 和更早的版本；Windows 全部是 0.4.0 的早期候选版。没有切换成功的情况不在日志里，所以这些数字不能当作成功率。
- **下载大小：** 0.4.0 的安装包，Mac 5.7 MB，Ubuntu 6.7 MB，Windows 7.6 MB。
- **内存和 CPU：** 0.4.0 启动后 7 到 9 分钟测的。Ubuntu 是 12.8 MB（后台服务的 PSS，没有打开窗口），Mac 是 27 MB（footprint）。两种量法不同，不能互相比较。60 秒内占用的 CPU，Ubuntu 约为单个核心的 0.02%，Mac 约 0.07%。Windows 没有测。
- **同步：** 在一台 Linux 电脑上运行两个 HubClip，来回复制 200 字节左右的文字，共 40 次，用时 1 到 9 毫秒；3 MB 的图片共 10 次，用时 23 到 56 毫秒。两台真实电脑之间还要加上网络的时间。Mac 每 0.25 秒检查一次剪贴板，所以从 Mac 复制时最多再多等 0.25 秒。

</details>

## 和其他办法比一比

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/steps-zh-dark.webp">
  <img src="docs/images/steps-zh-light.webp" alt="没有 HubClip：按 Hub、拿电视遥控器、打开输入源、选另一个 HDMI。有 HubClip：按 Hub，键盘、鼠标和电视一起换过去。">
</picture></p>

| | HubClip | [display-switch](https://github.com/haimgel/display-switch) | [SimpleKVM](https://github.com/fiddyschmitt/SimpleKVM) | [Deskflow](https://github.com/deskflow/deskflow) |
|---|---|---|---|---|
| 做什么 | 按 USB 切换器，屏幕跟着切，还能共用剪贴板 | 按 USB 切换器，显示器跟着切 | 按 USB 切换器或快捷键，显示器跟着切 | 不用切换器，通过网络共用一套键盘鼠标 |
| 切换 LG 电视 | 支持 | 没有写明 | 没有写明 | 不切换画面 |
| 切换普通显示器 | 实验功能 | 支持 | 支持 | 不切换画面 |
| 共用剪贴板 | 文字和图片 | 没有写明 | 没有写明 | 支持 |
| 系统 | macOS、Ubuntu、Windows（测试版） | macOS、Windows、Linux | Windows、macOS | Windows、macOS、Linux、BSD |

只用普通显示器的话，display-switch 或 SimpleKVM 现在更合适。需要传文件的话，HubClip 还做不到；UGREEN 有一款同类切换器[写明支持文件同步和跨屏拖动](https://www.amazon.com/UGREEN-Cross-Screen-Computers-Switcher-Controller/dp/B0DPQPN72X)。

表格根据各项目 2026 年 11 月的说明页整理，“没有写明”不等于做不到。我们没有实测过它们的速度，所以这里只比功能。

## 支持什么

| | 支持 | 实际试过 |
|---|---|---|
| Mac | Apple 芯片，macOS 14 及以上 | macOS 27.3 |
| Ubuntu | 24.04 及以上 | 26.04 |
| Windows（测试版） | 64 位 Windows 11 | 用一台电脑试过设置向导、切换电视和共用剪贴板 |
| Hub | UGREEN CM691 | CM691 |
| 电视 | 使用 webOS 系统的 LG 电视 | 一台 2025 年的 OLED |

在 Windows 上，切走后几秒内又切回来，电视以前会留在另一台。0.4.0 已修好这个问题，在 Windows 电脑上模拟按 Hub 测试通过。两台电脑的 HubClip 没有互相连上时，只停大约 2 秒就切回来，电视仍可能留在另一台。登录 Windows 后自动启动还没有实际试过。

没有这些 Hub 或电视，也可以只用剪贴板。

## 安装

两台电脑都要装。

### Mac（Apple 芯片）

1. 打开下载的文件，把 HubClip 拖进“应用程序”。
2. 打开 HubClip。macOS 会提示无法验证，点“完成”。这是因为 HubClip 还没有在 Apple 登记。
3. 打开“系统设置”里的“隐私与安全性”，往下找到 HubClip，点“仍要打开”。只需要做这一次。

### Ubuntu

1. 右键点下载的文件，选“属性”，打开“作为程序执行”。
2. 双击它，就装好了。

打不开的话，看[使用说明](docs/GUIDE.zh-CN.md#ubuntu-打不开下载的文件)。

### Windows（测试版）

1. 打开下载的文件。安装程序还没有签名，Windows 可能会提示“Windows 已保护你的电脑”。点“更多信息”，再点“仍要运行”。
2. 点“安装”。

如果浏览器或 Windows 还是拦着，看[使用说明](docs/GUIDE.zh-CN.md#windows-拦下安装程序)。

## 普通显示器

在三个系统上，普通显示器都可以跟着 Hub 按钮切换。这是实验功能，还没在真实显示器上试过。Mac 要用 Apple 芯片，有些 Mac 自带的 HDMI 口可能传不了切换命令。先在显示器自己的菜单里打开 DDC/CI，再在每台电脑上用 HubClip 设置向导设置一次。有些显示器只听当前正在显示的那台电脑。HubClip 这时会请另一台电脑切换输入，所以两台电脑都要开着，在 HubClip 里互相连接，并装同一个版本。

## 隐私

HubClip 没有账号，也没有服务器，复制的内容只在你自己的电脑之间加密传输。历史保存在你的电脑上，没有加密，所以清空之前，复制过的密码也可能留在里面。每次登录或重启电脑后，HubClip 会自动清空历史；你也可以随时点“清空”，两台电脑一起清。固定的内容会保留。[了解详情](docs/GUIDE.zh-CN.md#隐私)

## 更多

[使用说明](docs/GUIDE.zh-CN.md) · [反馈问题](https://github.com/medking82/hubclip-app/issues) · [参与](CONTRIBUTING.md) · [自己编译（英文）](docs/DEVELOPING.md#build-it-yourself)

**许可证：** [GPL-3.0-only](LICENSE)。你可以免费使用、修改和分享 HubClip；把它或改过的版本分发给别人时，要用同样的许可证提供源代码。

HubClip 是独立项目，与 UGREEN、LG 及其他厂商没有关联，也未经它们认可。

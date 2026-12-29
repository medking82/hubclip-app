[English](README.md) | **简体中文**

# HubClip

两台电脑共用一套键盘鼠标时，按一下 Hub 上的按钮，电视画面也跟着切过去；在一台复制文字或图片，到另一台就能粘贴。

![按一下 Hub 按钮，键盘、鼠标和电视一起换到另一台电脑；复制过的文字和图片在两台电脑上都能找到](docs/images/overview-zh.png)

## 下载

<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-arm64.dmg"><img src="docs/images/download-mac-zh.png" height="48" alt="下载 Mac 版"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x86_64.AppImage"><img src="docs/images/download-ubuntu-zh.png" height="48" alt="下载 Ubuntu 版"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x64-Setup.exe"><img src="docs/images/download-windows-zh.png" height="48" alt="下载 Windows 测试版"></a>

免费，不用注册，以后会自动更新。

**Windows 版是测试版。** 设置向导、用 Hub 切换电视、共用剪贴板，只用一台 Windows 11 电脑、一台电视、一个 Hub 和一台 Mac 试过。切走后几秒内又切回来，只做过模拟测试；随 Windows 启动还没有用真正的登录试过。

**目前支持：**

- **电脑：** Apple 芯片的 Mac（macOS 14 及以上）、Ubuntu 24.04 及以上，或 64 位 Windows 11（测试版）
- **Hub：** 只在 UGREEN CM691 上试过
- **电视：** 使用 webOS 系统的 LG 电视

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

## 开始用

装好就能用：照常复制，再按 **Control+Command+V**（Mac）或 **Ctrl+Alt+V**（Ubuntu 和 Windows），就能找回之前复制过的文字和图片。

另外两项要先设置一次。在还没设置过的电脑上，设置向导会自己打开，带你找到电视和它的 HDMI 口、认识 Hub 的按钮，再用 6 位数字连上另一台电脑。每一步都可以跳过，以后从 HubClip 的设置里还能再打开。详细说明：

- [让电视跟着按钮切换](docs/GUIDE.zh-CN.md#让电视跟着按钮切换)
- [让两台电脑共用剪贴板](docs/GUIDE.zh-CN.md#让两台电脑共用剪贴板)

## 普通显示器

Ubuntu 上的普通显示器也可以跟着 Hub 按钮切换。这是实验功能，还没在真实显示器上试过。先在显示器自己的菜单里打开 DDC/CI，再在每台电脑上用 HubClip 设置向导设置一次。有些显示器只听当前正在显示的那台电脑。HubClip 这时会请另一台电脑切换输入，所以两台电脑都要开着，并在 HubClip 里互相连接。目前另一台也要是 Ubuntu 才行。

## 隐私

HubClip 没有账号，也没有服务器，复制的内容只在你自己的电脑之间加密传输。历史保存在你的电脑上，没有加密，所以清空之前，复制过的密码也可能留在里面。每次登录或重启电脑后，HubClip 会自动清空历史；你也可以随时点“清空”，两台电脑一起清。固定的内容会保留。[了解详情](docs/GUIDE.zh-CN.md#隐私)

## 更多

[使用说明](docs/GUIDE.zh-CN.md) · [反馈问题](https://github.com/medking82/hubclip-app/issues) · [参与](CONTRIBUTING.md) · [自己编译（英文）](docs/DEVELOPING.md#build-it-yourself) · [GPL-3.0 许可证](LICENSE)

HubClip 是独立项目，与 UGREEN、LG 及其他厂商没有关联，也未经它们认可。

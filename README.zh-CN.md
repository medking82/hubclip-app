[English](README.md) | **简体中文**

# HubClip

两台电脑共用一套键盘鼠标时，按一下 Hub 上的按钮，电视画面也跟着切过去；在一台复制文字或图片，到另一台就能粘贴。

![按一下 Hub 按钮，键盘、鼠标和电视一起换到另一台电脑；复制过的文字和图片在两台电脑上都能找到](docs/images/overview-zh.png)

## 下载

<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-arm64.dmg"><img src="docs/images/download-mac-zh.png" height="48" alt="下载 Mac 版"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x86_64.AppImage"><img src="docs/images/download-ubuntu-zh.png" height="48" alt="下载 Ubuntu 版"></a>

免费，不用注册，以后会自动更新。Windows 版还在开发，目前不能下载。

**目前支持：**

- **电脑：** Apple 芯片的 Mac（macOS 14 及以上），或 Ubuntu 24.04 及以上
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

## 开始用

装好就能用：照常复制，再按 **Control+Command+V**（Mac）或 **Ctrl+Alt+V**（Ubuntu），就能找回之前复制过的文字和图片。

另外两项要先设置一次。目前还得改一个文本文件、输入几条命令，照着做就行：

- [让电视跟着按钮切换](docs/GUIDE.zh-CN.md#让电视跟着按钮切换)
- [让两台电脑共用剪贴板](docs/GUIDE.zh-CN.md#让两台电脑共用剪贴板)

## 隐私

HubClip 没有账号，也没有服务器，复制的内容只在你自己的电脑之间加密传输。历史保存在你的电脑上，没有加密，所以复制过的密码也可能留在里面。[了解详情](docs/GUIDE.zh-CN.md#隐私)

## 更多

[使用说明](docs/GUIDE.zh-CN.md) · [反馈问题](https://github.com/medking82/hubclip-app/issues) · [参与](CONTRIBUTING.md) · [自己编译（英文）](docs/DEVELOPING.md#build-it-yourself) · [GPL-3.0 许可证](LICENSE)

HubClip 是独立项目，与 UGREEN、LG 及其他厂商没有关联，也未经它们认可。

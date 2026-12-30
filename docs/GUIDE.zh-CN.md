[English](GUIDE.md) | **简体中文** | [回到首页](../README.zh-CN.md)

# HubClip 使用说明

- [打开和粘贴](#打开和粘贴)
- [用设置向导设置](#用设置向导设置)
- [让电视跟着按钮切换](#让电视跟着按钮切换)
- [让显示器跟着按钮切换](#让显示器跟着按钮切换)
- [让两台电脑共用剪贴板](#让两台电脑共用剪贴板)
- [在终端里使用](#在终端里使用)
- [让 AI 工具使用剪贴板](#让-ai-工具使用剪贴板)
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

**清空**会立即清掉历史和当前能粘贴的内容，两台电脑一起清，不会再问一次。另一台没连上时，等连上后再清。两台都要是 0.4.0 或更新的版本。在哪台电脑上固定的内容，就留在哪台电脑上。

每次登录或重启电脑后，这台电脑的历史会从零开始，只留固定的内容。之前复制的不会从另一台同步回来，另一台自己的历史不受影响。锁屏、解锁和 HubClip 自动更新都不会清空。想保留历史，可以在设置里关掉“登录时清空”。

Mac 上想让 HubClip 开机后自动运行，请在它的设置里打开“登录时打开”。Ubuntu 会自动这样做，不想要就在设置里关掉“登录时打开”。Windows 在安装时选择，以后也能在设置里改。

![Mac 上的 HubClip，浅色和深色](images/mac-zh.webp)

![Ubuntu 上的 HubClip，浅色和深色](images/ubuntu-zh.webp)

## 用设置向导设置

在还没设置过的电脑上，向导会自己打开。以后想再打开，在 HubClip 的设置里找到“设置向导”，点“打开”。每一步都可以跳过。

1. **在第一台电脑上，** 先打开电视，准备好遥控器。HubClip 会列出找到的屏幕，留下要跟着按钮切的。在电视上选“允许”，再确认这台电脑接的 HDMI 口。找不到电视的话，可以填写它的地址，在电视的网络设置里能看到。
2. 按提示按 4 次 Hub 上的按钮，让 HubClip 认识它。两台电脑都要开着，并且都接在 Hub 上。
3. 向导会显示 6 位数字，10 分钟内有效，只能用一次。
4. **在另一台电脑上，** 打开 HubClip，点“加入另一台”，输入这 6 位数字。电视和按钮的设置会一起带过来，两台开始共用剪贴板。电视会再问一次，选“允许”。

两台都要装 HubClip 0.4.0 或更新的版本，并且在同一个网络里。Windows 问是否允许 HubClip 使用网络时，选“允许”。

下面几节讲的是怎样用文本文件手动设置。向导设置成功的话，不用看。

## 手动设置：打开终端和设置文件

手动设置要用到“终端”和一个设置文件。两台电脑各自有一份设置文件。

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

**Windows** 不用终端。右键点时钟旁边的 HubClip 图标，选“设置…”，再点“打开设置文件夹”。里面没有 `config.toml` 的话，用记事本新建一个，保存类型要选“所有文件”，否则会变成 `config.toml.txt`。重启 HubClip：右键点图标，选“退出 HubClip”，再从开始菜单打开。

## 让电视跟着按钮切换

[设置向导](#用设置向导设置)会替你做好。手动设置的话，两台电脑都要做一遍。

1. 在设置文件里加上这几行，把电视的名称或 IP 地址、这台电脑接的 HDMI 口换成你自己的。IP 地址可以在电视的网络设置里找到。

   ```toml
   [tv]
   host = "tv.local"   # 电视的名称或 IP 地址
   hdmi = 2            # 这台电脑接在电视的哪个 HDMI 口
   ```

2. 打开电视，在终端运行下面的命令，然后在电视上选“允许”。

   ```bash
   hubclip pair
   ```

   提示找不到 `hubclip` 的话，看[在终端里使用](#在终端里使用)。

   Windows：重启 HubClip，打开设置，在“屏幕”里点“重新配对”。

3. 重启 HubClip，再按 Hub 上的按钮试试。

## 让显示器跟着按钮切换

在三个系统上，普通显示器都可以跟着 Hub 按钮切换。这是实验功能，还没在真实显示器上试过。Mac 要用 Apple 芯片，有些 Mac 自带的 HDMI 口可能传不了切换命令。先在显示器自己的菜单里打开 DDC/CI，再在每台电脑上用 HubClip 设置向导设置一次。有些显示器只听当前正在显示的那台电脑。HubClip 这时会请另一台电脑切换输入，所以两台电脑都要开着，在 HubClip 里互相连接，并装同一个版本。要重新查找，打开 HubClip 的设置，点“添加屏幕”旁边的“查找”。设置过显示器以后，0.3.2 和更早的版本读不了这份设置，会打不开。要退回这些版本，请先在设置里移除显示器。

## 让两台电脑共用剪贴板

两台电脑靠同一个密钥文件互相认出对方。**拿到这个文件的人就能加入你的剪贴板**，所以不要用邮件或聊天软件传它。

[设置向导](#用设置向导设置)用 6 位数字就能替你做好。

如果一台电脑装了两个系统，比如 Ubuntu 和 Windows，用向导把两个系统各连一次就行。连第二个时，在「设置」的「剪贴板」里点「再加一台」，会显示新的数字，再到另一个系统里输入。HubClip 会同时记住它们，哪个开着就连哪个。最多记住最近连过的 4 台电脑或系统。按“清空”时没开着的那个系统，等下次连上后再清。负责记住它们的那台电脑要装 0.4.0 或更新的版本。

手动设置的话：

1. 在其中一台的终端运行下面的命令，生成密钥文件 `~/.config/hubclip/clipboard-key`。

   ```bash
   hubclip new-clipboard-key
   ```

   提示找不到 `hubclip` 的话，看[在终端里使用](#在终端里使用)。

   Windows 上没有这条命令。请用设置向导，或者在 Mac 或 Ubuntu 那台上做这一步。

2. 把这个文件复制到另一台电脑的相同位置，可以用 U 盘或 `scp`。用 U 盘的话，复制完把 U 盘上的那份删掉。`.config` 是隐藏文件夹：在 Mac 的“访达”里按 Command+Shift+. 显示，在 Ubuntu 的“文件”里按 Ctrl+H。在 Windows 上，这个文件要放进设置文件夹 `%APPDATA%\HubClip`。
3. 只在其中一台的设置文件里加上另一台的名称或 IP 地址：

   ```toml
   [clipboard]
   peer = "pc.local"
   ```

4. 重启两台的 HubClip，在一台复制，到另一台粘贴试试。

没有写 `peer` 的那台负责等待连接。它如果开着防火墙，要放行 TCP 47815 端口。

### 防火墙

用 6 位数字连接时，如果只有一台开着防火墙，什么端口都不用放行，HubClip 会从能连通的那一边连接。两台都开着的话，在其中一台放行 TCP 47815 和 47816 端口。47815 用来同步剪贴板，47816 只在配对时使用。0.5.1 起固定用 47816；更早的版本，请在配对时先关掉其中一台的防火墙。两台电脑靠 mDNS（UDP 5353 端口）找到对方，Ubuntu 自带的防火墙默认放行这个端口。

端口拒绝连接不一定是故障。47816 只在配对时打开，47815 只在负责等待连接的那一台打开。

想停止共用，就在 `[clipboard]` 下面写 `sync = false`。

## 在终端里使用

三个系统上，HubClip 都带一个管理剪贴板的命令。它要和正在运行的 HubClip 通信，所以 HubClip 要先开着；在 Ubuntu 上，后台服务在运行就行。

直接输入 `hubclip` 加下面的命令就行。如果提示找不到 `hubclip`：

- **Mac：** 运行一次下面这行，再新开一个终端窗口。它给命令起一个短名字，不用输入密码。

  ```bash
  echo 'alias hubclip=/Applications/HubClip.app/Contents/MacOS/hubclip-command' >> ~/.zshrc
  ```

  如果 HubClip 装在你自己的用户文件夹里的“应用程序”，把 `/Applications` 换成 `~/Applications`。

- **Ubuntu：** 第一次安装后，退出登录再登录一次。
- **Windows：** 0.5.1 起可以这样用，要新开一个终端窗口。

脚本和 AI 工具可能需要完整路径：

| | 完整路径 |
|---|---|
| Mac | `/Applications/HubClip.app/Contents/MacOS/hubclip-command` |
| Ubuntu | `~/.local/bin/hubclip` |
| Windows | `%LOCALAPPDATA%\Programs\HubClip\hubclip-command.exe` |

| 命令 | 作用 |
|---|---|
| `hubclip copy "文字"` | 复制一段文字，已连接的电脑也会收到 |
| `cat notes.txt \| hubclip copy` | 复制管道传来的内容，可以是文字或 PNG 图片 |
| `hubclip copy --file picture.png` | 复制文本文件或 PNG 图片里的内容 |
| `hubclip paste` | 输出最新一条；图片用 `hubclip paste > picture.png` 保存 |
| `hubclip list` | 列出历史，每条都有编号；`--json` 给脚本用，`-n 10` 只看最新 10 条 |
| `hubclip paste 1a2b` | 输出编号以 `1a2b` 开头的那条 |
| `hubclip pin 1a2b`、`unpin`、`remove` | 固定、取消固定或删除那条 |
| `hubclip clear` | 清空这台和已连接电脑上的历史，保留固定的 |
| `hubclip link` | 显示 6 位数字，到另一台输入；`hubclip link 123456` 用另一台显示的数字连接 |
| `hubclip update` | 立即检查新版并安装，装好后 HubClip 会自己重新启动 |
| `hubclip connect` | 连接这台电脑上的 [AI 工具](#让-ai-工具使用剪贴板) |
| `hubclip status` | 查看剪贴板、Hub 和电视的状态 |

在 Windows PowerShell 5.1 里，用管道传中文会变成问号。请把文字直接写在引号里，或用 `--file`。

### 没有桌面的 Ubuntu

服务器这类没有屏幕的 Ubuntu 电脑也能共用剪贴板，不需要 Hub，也不需要电视。在上面复制和粘贴，用的就是前面这些命令。

1. 把 AppImage 下载到那台电脑，安装时不装窗口：

   ```bash
   chmod +x HubClip-x86_64.AppImage
   ./HubClip-x86_64.AppImage install --headless
   ```

   如果提示缺少 FUSE，在第二行最前面加上 `APPIMAGE_EXTRACT_AND_RUN=1 `。

2. 退出登录后，HubClip 应该继续运行。安装程序自己设置不了时，会显示下面这条命令，运行一次就行：

   ```bash
   sudo loginctl enable-linger $USER
   ```

3. 连接两台电脑。在另一台打开[设置向导](#用设置向导设置)，走到显示 6 位数字的那一页，再到这台输入：

   ```bash
   hubclip link 123456
   ```

   提示找不到 `hubclip` 的话，退出登录再登录一次。

   反过来也可以：在这台运行 `hubclip link`，再到另一台输入显示的数字，用向导或者在终端里运行 `hubclip link 123456` 都行。两台电脑要在同一个网络里。

4. 试一下：在另一台复制一段文字，再到这台运行 `hubclip paste`。反方向也可以：在这台运行 `echo hello | hubclip copy`，再到另一台粘贴。

两台互相找不到的话，看[防火墙](#防火墙)。电脑每次重启后，历史会自动清空。重新登录（比如用 SSH）以后 HubClip 再次启动时，历史也可能清空；固定的条目会保留。以后想加上窗口，用 `install --desktop` 再运行一次 AppImage。

## 让 AI 工具使用剪贴板

HubClip 自带 MCP 服务，Claude、Codex、Cursor 和其他支持 MCP 的 AI 工具都可以用它读写剪贴板。它就在上面那个命令里，不会另开网络端口。AI 工具要运行在装了 HubClip 的电脑上；只在网页或云端运行的 AI 连不到它。

### 从列表里选

```bash
hubclip connect
```

它会列出这台电脑上的 AI 工具。用方向键选，按回车连接，按 Esc 结束，然后重新打开那个工具。在脚本里用，或者让 AI 替你运行时，直接写名字：`hubclip connect claude codex`。它认识 Claude Code、Codex、Hermes Agent、OpenCode、Qwen Code、Gemini CLI、GitHub Copilot CLI 和 Antigravity，需要 HubClip 0.5.1 或更新的版本。

### 用命令添加的工具

`hubclip connect` 就是替你运行下面这些命令。想自己来的话，找到你用的工具，把那一行运行一次。下面是 Ubuntu 的写法。在 Mac 上，把 `~/.local/bin/hubclip` 换成 `/Applications/HubClip.app/Contents/MacOS/hubclip-command`；在 Windows 的 PowerShell 里，换成 `"$env:LOCALAPPDATA\Programs\HubClip\hubclip-command.exe"`。

| 工具 | 命令 | 测试情况 |
|---|---|---|
| Claude Code | `claude mcp add -s user hubclip -- ~/.local/bin/hubclip mcp` | 能连上 |
| Codex | `codex mcp add hubclip -- ~/.local/bin/hubclip mcp` | 能连上 |
| Hermes Agent | `hermes mcp add hubclip --command ~/.local/bin/hubclip --args mcp` | 能连上 |
| OpenCode | `opencode mcp add hubclip -- ~/.local/bin/hubclip mcp` | 能连上 |
| Qwen Code | `qwen mcp add hubclip ~/.local/bin/hubclip mcp` | 能连上 |
| Gemini CLI | `gemini mcp add -s user hubclip ~/.local/bin/hubclip mcp` | 能连上 |
| GitHub Copilot CLI | `copilot mcp add hubclip -- ~/.local/bin/hubclip mcp` | 设置能保存，没试连接 |
| Antigravity | `agy mcp add hubclip -- ~/.local/bin/hubclip mcp` | 没试过 |

“能连上”是指工具连到了 HubClip，并看到了它提供的功能。这些是 2026 年 12 月在 Linux 上测的，Codex 在 Mac 上也测过。

- ChatGPT 桌面应用和编辑器里的 Codex 用的是同一份设置，运行一次 Codex 的命令就都有了。
- OpenCode 的命令请在用户主文件夹里运行，这样所有项目都能用。
- Gemini CLI 只在你设为信任的文件夹里启动 HubClip。
- Hermes Agent 会问要不要启用这些工具，要回答 Y，否则不会保存。在脚本里运行时，在命令前面加上 `yes |`。
- Hermes Agent 提示缺少 MCP 组件的话，先运行 `pip install 'hermes-agent[mcp]'`，再添加一次。

### 用设置文件添加的工具

把下面这段加进工具的设置文件，再重新打开工具。这里写的是 Mac 的路径。一定要写完整路径，不能用 `~`。Ubuntu 上是 `/home/你的用户名/.local/bin/hubclip`；Windows 上是 `C:\\Users\\你的用户名\\AppData\\Local\\Programs\\HubClip\\hubclip-command.exe`，反斜杠要写两个。

```json
{
  "mcpServers": {
    "hubclip": {
      "command": "/Applications/HubClip.app/Contents/MacOS/hubclip-command",
      "args": ["mcp"]
    }
  }
}
```

| 工具 | 设置文件 | 测试情况 |
|---|---|---|
| Claude Desktop | 在设置的 Developer 里点 Edit Config | 没试过 |
| Cursor、Grok Build | `~/.cursor/mcp.json` | 没试过 |
| Windsurf、Devin | `~/.config/devin/mcp_config.json`；Windows 上是 `%APPDATA%\devin\mcp_config.json` | 没试过 |
| Antigravity | `~/.gemini/config/mcp_config.json` | 没试过 |

**VS Code：** 打开命令面板，运行 **MCP: Add Server**，选 **Command (stdio)**，输入 HubClip 的完整路径，后面加空格和 `mcp`。没试过。

### AI 工具在另一台电脑上

**让工具连它自己那台电脑上的 HubClip**，按前面的方法添加就行。两台电脑连接以后，两边新复制的内容它都有，工具复制的内容也会传到两边。比如 Mac 上的 AI 工具，可以直接读到在无桌面服务器上复制的内容，反过来也一样。

只有工具所在的电脑没装 HubClip 时，才需要用 SSH 转接到装了的那台。你要能用密钥登录那台电脑，不用输入密码；工具的每个会话都会新开一条 SSH 连接。HubClip 不为 AI 工具开网络端口，所以这种情况只能走 SSH。把 `server` 换成你自己的电脑；这里写的是 Ubuntu 的路径。

| 工具 | 命令 |
|---|---|
| Claude Code | `claude mcp add -s user hubclip-server -- ssh -o BatchMode=yes -T server .local/bin/hubclip mcp` |
| Codex | `codex mcp add hubclip-server -- ssh -o BatchMode=yes -T server .local/bin/hubclip mcp` |
| Hermes Agent | `hermes mcp add hubclip-server --command ssh --args -o BatchMode=yes -T server .local/bin/hubclip mcp` |

这三个在 2026 年 12 月都测过，能连上。

### 其他工具

只要支持 MCP，就找添加本地服务（local 或 stdio）的地方。命令填 HubClip 的完整路径，参数只有一个：`mcp`。上面的位置来自各家 2026 年 12 月的官方文档，以后可能会变。

### AI 工具能做什么

AI 工具可以列出、搜索和读取历史，复制文字，重新复制以前的某一条，固定或取消固定，查看状态，把电视切到这台电脑。它不能删除条目、清空历史或连接电脑。

**它能读到历史里的全部内容，包括你复制过的密码**，读到的内容会发给这个 AI 工具的厂商。介意的话先清空历史，并且只连接你信任的工具。

## 系统会问你要的权限

- **Mac：** 允许访问本地网络，允许读取你复制的内容。想让 HubClip 替你粘贴，macOS 27.3 起需要“系统与 App 保护覆盖”（要选允许所有 App），更早的版本需要“辅助功能”。
- **Ubuntu：** 第一次粘贴时，系统会问是否允许 HubClip 控制键盘。
- **Windows：** 粘贴不需要额外权限。

不给粘贴权限也能用：HubClip 只负责复制，你再自己按粘贴快捷键。

## 隐私

- HubClip 没有账号，没有服务器，也不收集使用数据。它只和你的电视、你的另一台电脑通信，检查新版本时会连接 GitHub。
- 两台电脑之间传输的内容是加密的，只有持有你密钥的电脑才能加入。
- [你自己连接的 AI 工具](#让-ai-工具使用剪贴板)能读取历史。你不主动连接，就没有工具能通过 MCP 读取。
- **存在硬盘上的历史没有加密。** 文件只有你自己的系统账号能读取。自动清空发生在登录后 HubClip 启动时，所以关机期间历史还在硬盘上；介意的话，关机前先点“清空”。固定的内容不会自动清掉，请不要固定密码。
- 密码管理器标记为私密的内容不会记录。从其他地方复制的密码，会和普通文字一样被记录，直到历史被清空。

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
| Linux | Ubuntu 24.04 及以上。只在 26.04 上试过。其他 GNOME 桌面需要 GTK 4.14 和 libadwaita 1.5。没有桌面的安装方式在一台服务器上试过，和 Mac 连接正常。 |
| Windows | 测试版。64 位 Windows 11，在两台电脑上试过，其中一台接了 Hub 和电视，并连着一台 Mac。切走后几秒内又切回来的问题，0.4.0 已修好，在 Windows 电脑上模拟按 Hub 测试通过。两台电脑的 HubClip 没有互相连上时，只停大约 2 秒就切回来，电视仍可能留在另一台。 |
| Hub | 只在 UGREEN CM691 上试过。切换方式相同的其他 Hub 也许能用，要在设置文件里填写型号信息，见[开发文档](DEVELOPING.md#other-hubs)（英文）。 |
| 电视 | 使用 webOS 的 LG 电视，只试过一台 2025 年的 OLED。其他电视还不支持。 |

# Jino的小岛

**Windows 10 / 11 x64 · V1.2.11 悬浮任务栏与交互光感 · XUAN-JI**

Jino 住在屏幕边缘。听歌时，它戴上耳机，陪你看一行歌词。专注时，把它收成一条进度条。想调音量、看日历或打开常用应用，把鼠标移到那双点阵眼睛上就好。

[下载安装包](https://github.com/XUAN-JI-01/jino-island/releases/download/v1.2.11/Jino-Island-v1.2.11-windows-x64-Setup.exe)　[便携版 ZIP](https://github.com/XUAN-JI-01/jino-island/releases/download/v1.2.11/Jino-Island-v1.2.11-windows-x64.zip)　[让 AI 帮我安装](docs/AI-INSTALL.md)　[设计规范](DESIGN.md)　[本版更新](https://github.com/XUAN-JI-01/jino-island/releases/tag/v1.2.11)

## 单击切换，长按展开

<p align="center"><img src="docs/images/v1.2.11/controls.png" width="48%" alt="系统控制卡的音乐、连接、亮度和音量"> <img src="docs/images/v1.2.8/wifi.png" width="48%" alt="长按无线开关打开网络选项"></p>

听歌时可以在同一张卡里切歌、调音量和亮度。单击 Wi-Fi 或蓝牙切换状态，长按约半秒或右键查看选项。连接多台显示器时，长按亮度滑杆选择要调整的屏幕。

## 展开首页，常用信息一眼可见

<p align="center"><img src="docs/images/v1.2.11/home.png" width="680" alt="经典主题首页，时间、日历、快捷控制与设备"></p>

左侧是时间、Jino 和 CPU 走势，日历显示在中间。调节亮度或音量，直接拖动右侧滑块。底部保留常用应用。已保存的自定义布局会继续使用。

## 自己安排悬浮任务栏

<p align="center"><img src="docs/images/v1.2.11/dock.png" alt="左侧为开始和搜索，中间为固定应用，右侧为系统入口和时钟"></p>

在 **设置 → 任务栏** 打开「显示悬浮任务栏」。鼠标经过时，整条胶囊随指针伸展，相邻图标向两侧让开。在运行中的应用上稍停，移入预览后点击想切换的窗口。点击缩略图右上角可关闭该窗口。多个窗口可翻页，移开鼠标或按 Esc 收起预览。

任务栏可以跟随主屏、指定屏幕、所有屏幕，或随指针在屏幕边缘停留切换。按需开启 Win + 1 到 9，可按任务栏上的顺序切换应用。右键图标可固定、取消固定、打开属性，或调用 Windows 提供的跳转列表。

单击开始图标打开常用应用，点四格图标浏览分页启动台。文件堆栈支持弧形和列表两种排列。点状态圆环打开系统控制，滚轮调音量。右键空白位置进入设置。

点上箭头打开小岛托盘，移开鼠标或按 Esc 就能收起。Windows 没有提供可用图标时，面板会列出运行中的应用。

任务栏跟随小岛主题，大小和固定的应用可单独设置。支持导入可读取的 Windows 固定快捷方式。暗点表示运行中的应用，亮点表示当前应用。选「智能避让」后，窗口挡住它时自动隐藏。在对应的工作区边缘中央稍停就能唤出。默认关闭，开启后保留 Windows 自带任务栏。[查看任务栏设置](docs/images/v1.2.11/settings.png) · [使用方法](使用说明.md)

点放大镜搜索应用与设置，留空查看本次运行最近打开的十项。在「通用 → 小岛搜索」可分别开启 Alt + 空格和 Everything 文件搜索。已有 Everything 实例时沿用其索引，否则默认只索引桌面、文档和下载目录。

## 看日程，也看时间花在哪里

<p align="center"><img src="docs/images/v1.2.9/calendar.png" width="48%" alt="左边的当日安排与右边的月历"> <img src="docs/images/v1.2.8/health.png" width="48%" alt="屏幕使用时间与应用分布"></p>

在月历上点一天，左侧列出当天安排。日程多时可以滚动查看，底部的「添加日程」始终可见。「健康」中的屏幕使用时间可按应用查看今天和近七天的前台使用时长，默认关闭。启用后只在本机统计。

## 用圆环对比额度和电量

<p align="center"><img src="docs/images/v1.2.8/quota.png" width="48%" alt="两个周期的剩余额度"> <img src="docs/images/v1.2.7/devices.png" width="48%" alt="无线设备名称、电量与连接状态"></p>

在首页可以把额度放在一起，也可以单独放置 Codex、WorkBuddy 或即梦。AI 额度卡用圆环显示剩余比例，周期写在下方。无线设备按名称、图标、状态分行显示。电量以设备实际报告为准。

## 一眼看清新消息

<p align="center"><img src="docs/images/v1.2.7/message.png" alt="微信新消息及查看、已读、关闭按钮"></p>

在「设置 → 外观」开启提醒光影。微信、钉钉等应用使用品牌色渐变，未识别来源使用默认色。颜色约 1.05 秒铺满胶囊，单条提醒仍停留约 7.75 秒。

## 文件放进中转站，文字留在剪贴板

<p align="center"><img src="docs/images/v1.2.8/shelf.png" width="48%" alt="中转站的文件拖放区"> <img src="docs/images/v1.2.8/clipboard.png" width="48%" alt="剪贴板的清空与固定按钮"></p>

在**中转站**里拖入文件或点「＋」选择，点一下打开原件。小岛只记位置，清空列表会保留原文件。在**剪贴板**里点一行再次复制，点图钉保留常用内容。两个入口可以分别开关。

## 把小岛放在顺手的位置

- **移动**　拖到喜欢的屏幕边缘，松手吸附。按住 Alt 拖动可调整胶囊里的组件顺序。
- **展开**　悬停在项目上打开对应卡片。悬停在 Jino 或空白处回到首页。自定义画布支持拖放、缩放和邻边对齐。
- **收起**　托盘右键开启「简洁模式」，只留活跃内容。在「通用」里还能为小岛设置唤起快捷键、按键穿透和全屏游戏防误触。

## 把首页排成自己喜欢的样子

在「设置 → 主页」点「添加组件」，从分类组件库里预览尺寸，挑选天气、音乐、日历等内容，拖动排列，选中后调整大小。点「保存」应用布局，或点「取消」保留原样。旧版自定义布局会保留到首次保存新版布局。

## 开始一段专注

<p align="center"><img src="docs/images/v1.2.7/focus.png" width="452" alt="专注计时与胶囊进度圈"></p>

点播放键开始，点暂停键暂歇。收起后仍能从小岛查看进度，启用任务栏时钟后还能在任务栏看到倒计时。

## 本地工具与积分

在「设置 → AI Agent → 本机工具」查看[连接教程](docs/images/v1.2.3/tools.png)，允许本机调用后再打开要接入的客户端开关。保持小岛运行，在客户端刷新 MCP 或重启客户端。看到「连接成功」后，可尝试查询专注状态。会话提醒可独立开启。只接入信任的客户端，工具可写入待办、提醒、查询日程标题和时间，并控制专注。

在「设置 → AI 额度 → 添加账号」选择即梦，填写备注，逐个在官方页面确认账号。账号可单独改名、常驻和清除。清除只移除小岛中的记录，官方工具的登录状态会保留。

## 瑞羊迎春

<p align="center"><img src="docs/images/v1.2.1/lantern.png" width="570" alt="红金胶囊上的抱灯小羊、听歌的 Jino 和祥云"></p>

在「设置 → 皮肤市场」[预览新年皮肤](docs/images/v1.2.1/market.png)，可以先试用 30 秒。桌面飘雪和迎新互动留在桌面层，应用窗口可以遮住雪花。岛顶积雪单独开启。磨砂玻璃随主题自动切换明暗。经典、磨砂玻璃和液态玻璃仍在外观设置中。

## 听一首歌，看看窗外

<p align="center"><img src="docs/images/v1.2.7/capsule.png" alt="胶囊里的点阵 Jino、歌词与律动条"></p>

<p align="center"><img src="docs/images/v1.2.11/music.png" width="48%" alt="音乐封面、同步歌词和播放控制"> <img src="docs/images/v1.2.9/weather.png" width="48%" alt="七日预报和返回概览按钮"></p>

**音乐**　歌词长句在固定宽度内滚动，点歌词或律动条进入音乐卡片。网易云音乐的时间信息不完整时，小岛会尝试读取播放控件。[标有「估算」的进度条](docs/images/v1.2.4/estimate.png)仅供参考，点当前歌词可校准。内置字体补充彝、藏、泰、日、韩等文字的缺字。

**天气**　展开先看实况和未来五天，点击五日预报区域查看[分时和七日预报](docs/images/v1.2.9/weather.png)。点「返回概览」或按 Esc 退出详情。天气图标来自 [Meteocons](https://github.com/basmilius/weather-icons)。和风天气支持预警提醒。可在天气设置里点「配置教程」查看十步图解。测试连接并选好城市后即可开启。组合模式用 Open-Meteo 获取常规天气，和风提供城市查询和预警。用量以和风控制台为准。

<p align="center"><img src="docs/images/v1.2.0/alert.png" width="360" alt="高温橙色预警示例"></p>

## 从下载到完成

<p align="center"><img src="docs/images/v1.2.3/downloading.png" width="48%" alt="Edge 下载过程中显示百分比"> <img src="docs/images/v1.2.3/complete.png" width="48%" alt="点击绿色的下载完成提示可定位文件"></p>

在「设置 → 外观」开启「下载进度」，小岛可识别 Edge 和 Chrome 的自定义下载目录。浏览器没有提供总大小时显示已接收量。下载完成后，点「查看」定位文件。

## 一天里的常用工具

| 想做什么 | 小岛能帮你 |
| --- | --- |
| 安排工作 | 日历、待办、番茄专注、喝水与久坐提醒，按排班估算收入和下班时间。 |
| 少切几次窗口 | 查看消息，暂存文件，找回剪贴板记录。开启下载进度后，完成时点绿色提示定位文件。 |
| 查看电脑状态 | 监测性能，控制音量和亮度，给设备改名。电量和充电状态以硬件能上报的数据为准。 |
| 和 AI 一起工作 | 查看接入的会话和额度。可选本机 MCP 让受信任的助手安排待办、设置提醒、查日程、控制专注。 |
| 换个心情 | 经典、磨砂玻璃、液态玻璃三种主题，皮肤市场可先试用。还可打开环境流光和新年飘雪。 |

## 安装与更新

首次使用默认黑色经典胶囊。运行安装包，或完整解压便携版后双击「Jino的小岛.exe」。已经安装的用户可从 **设置 → 关于 → 检查更新 → 下载并安装** 升级，保留个人配置。数据通常位于 `%LOCALAPPDATA%\Jino.Island`。

这是个人非盈利项目。图中为 Windows 客户端使用示例数据运行的界面。不同硬件、播放器和第三方接口的能力有差异。WorkBuddy 部分个人账户仍可能遇到 HTTP 403，真实余额自动同步有待验证。

[使用说明](使用说明.md) · [隐私说明](PRIVACY.md) · [更新日志](CHANGELOG.md) · [校验文件](https://github.com/XUAN-JI-01/jino-island/releases/download/v1.2.11/SHA256SUMS.txt)

## 源码

基于 XUAN-JI 的[大白的岛](https://github.com/XUAN-JI-01/dabai-island-capsule/tree/09259c00053135fefe279f08a11d905e247794d7) 开发。安装 Rust 与 Windows SDK 后，在 PowerShell 中运行 `scripts/build-capsule.ps1`。参见 [LICENSE](LICENSE) 和 [第三方许可](THIRD_PARTY_NOTICES.txt)。

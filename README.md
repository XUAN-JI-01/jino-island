# Jino的小岛

**V1.0.3 正式版 · Windows 10 / 11 x64 · 作者 XUAN-JI**

Jino 是住在桌面边缘的像素伙伴，两只眼睛由独立的方形 LED 点组成。平时收成一条灵动条，悬停后依次展开灵动胶囊与灵动卡片。可以在这里扫一眼歌词、消息、AI 会话和余额，也可以启动专注计时或桌面上的常用软件。

[下载 Windows EXE](https://github.com/XUAN-JI-01/jino-island/releases/download/v1.0.3/Jino-Island-v1.0.3-windows-x64-Setup.exe) · [便携 ZIP 与完整发布说明](https://github.com/XUAN-JI-01/jino-island/releases/tag/v1.0.3)

## 怎么使用

- **把常用信息放在手边。** 拖动胶囊移动位置，按住 Alt 拖动调整组件顺序。点击眼睛进入主页，可以自定义快捷应用。Jino 会跟随鼠标，也会对轻点、双击、长按和闲置作出反应。
- **减少来回切换窗口。** 消息、音乐、专注、健康、天气、日程、文件中转、剪贴板和待办都可从灵动卡片进入。还可以查看系统性能、无线设备电量和按排班估算的实时工资。
- **看见 AI 活动。** 支持接入的会话、工具状态和额度可显示在岛上。WorkBuddy 提供授权查询与可见钱包读取，个人账户可能遇到 HTTP 403，真实钱包余额变动后的自动刷新仍待验证。
- **选择适合电脑的外观。** 三种主题按图形开销从低到高依次为经典、磨砂玻璃和液态玻璃，可即时切换。

## 安装与更新

运行安装程序，或完整解压 ZIP 后打开「Jino的小岛.exe」。V1.0 和 V0.1.1 用户可从 **设置 → 关于 → 检查更新 → 下载并安装** 直接升级。个人配置位于 Windows 用户的本地数据目录，通常是 %LOCALAPPDATA%\Jino.Island。首次启动会尝试沿用旧版大白的岛的界面设置。

[使用说明](使用说明.md) · [隐私说明](PRIVACY.md) · [更新日志](CHANGELOG.md)

## 源码

基于 XUAN-JI 的[大白的岛](https://github.com/XUAN-JI-01/dabai-island-capsule/tree/09259c00053135fefe279f08a11d905e247794d7) 开发。安装 Rust 与 Windows SDK 后，在 PowerShell 中运行 `scripts/build-capsule.ps1`。参见 [LICENSE](LICENSE) 和 [第三方许可](THIRD_PARTY_NOTICES.txt)。

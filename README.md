# Jino的小岛

**V0.1.1 抢先体验版** · Windows x64 · 作者 XUAN-JI

Jino 是住在桌面边缘的像素小机器人。悬停可从灵动条展开为灵动胶囊和灵动卡片，点击角色进入主页，拖动移动位置，按住 Alt 拖动调整组件顺序。

[下载 Windows 安装包与便携包](https://github.com/XUAN-JI-01/jino-island/releases/tag/v0.1.1)

软件包含音乐歌词、消息、专注、健康提醒、天气、无线设备、电量与系统性能、日程、文件中转和 AI 额度。WorkBuddy 支持授权查询和读取可见的钱包窗口，成功与否取决于接口授权和客户端状态。

## 安装与设置

运行下载的安装程序，或解压便携包后打开 Jino的小岛.exe。首次启动会尝试沿用旧版大白的岛的界面设置。新项目使用独立安装目录和本地数据目录 `%LOCALAPPDATA%\Jino.Island`。

## 源码

基于 XUAN-JI 的[大白的岛](https://github.com/XUAN-JI-01/dabai-island-capsule/tree/09259c00053135fefe279f08a11d905e247794d7) 开发。安装 Rust 与 Windows SDK 后，在 PowerShell 中运行 `scripts/build-capsule.ps1`。参见 [LICENSE](LICENSE) 和 [第三方许可](THIRD_PARTY_NOTICES.txt)。

# Jino Dock 独立试用版

当前试用版基于 Jino 的小岛 V1.2.19。首次运行的五步引导包括语言、玻璃外观、图标和动效、显示位置及操作提示。应用安装在独立目录，试用设置保存在当前用户的 %LOCALAPPDATA%\Jino.Island.DockPreview。正式版和试用版共用单实例检查，切换时先从托盘退出。

![首次设置引导，示例数据渲染](images/dock-preview/setup.png)

## 交互

- 点阵打开开始菜单。固定应用可以按住拖动排序，右键管理。网络和音量打开同一块控制中心。时钟仍连接小岛日历和专注计时。
- 控制中心跟随点击的 Dock 所在屏幕。点无线图标切换 Wi-Fi，点下方文字选网络。点封面或标题打开音乐页。音量、亮度可点击、滚轮调节或上下拖动，调节时复用小岛的粒子效果。设备不可调时提供系统设置入口。
- 点击铅笔，再依次点两个快捷按钮交换位置，点完成保存。退出编辑时未确认的调整会随面板关闭而丢弃。
- 锁屏、睡眠、重启和关机都有独立确认界面。点击取消、按 Esc 或在面板外单击可以放弃。
- 在小岛设置的任务栏页可以重新打开引导、关闭悬停放大、改变玻璃底板或恢复普通布局。首次启动保留原生 Windows 任务栏。
- 屏幕锁定时隐藏 Dock 和引导。影响目标屏幕的全屏应用退出后，未完成的引导会重新显示。

## 实现

| 路径 | 职责 |
| --- | --- |
| src/taskbar.rs | 任务栏槽位、状态分发、按屏幕维护的窗口和配置 |
| src/taskbar/view.rs 与 motion.rs | 共用的任务栏预览、实际绘制、放大范围、相邻图标让位、拖动与命中 |
| src/taskbar/setup.rs | 引导中的语言、外观、图标、屏幕选择和示例预览 |
| src/taskbar/quick.rs | 控制中心的定位、工作区边界、窗口收起与经确认的电源操作 |
| src/control_page/dock_sheet.rs | 四列网格、媒体控制、设备状态、编辑和二次确认 |
| src/control_page.rs | 亮度和音量的共享滑杆和亮暗分区绘制 |
| assets/capsule-defaults.txt 和 src/capsule_profile.rs | 首次配置、液态玻璃默认值、与正式版隔离的数据目录 |
| src/taskbar/native_tests.rs | 操作测试与多档 DPI 渲染 |
| installer/dock-preview.nsi | 当前用户独立安装包定义 |

## 构建与核对

在 Windows 中使用 Rust 和项目锁文件。保留项目本身的 vendor、资源和 SDK 材质功能。

```powershell
cargo build --locked --release --features sdk-material --target x86_64-pc-windows-gnu --bin daozai --bin daozai-codex-adapter
cargo test --locked --release --features sdk-material --target x86_64-pc-windows-gnu --lib taskbar:: -- --test-threads=1
```

导出示例时，将 CAPSULE_DESK_SHOTS 指向单独的空文件夹。设置 JINO_NATIVE_DOCK_SHOTS 和 JINO_DOCK_FILM 为 1 可以由任务栏测试导出展开、放大、反向移动、点击与收起帧。每次测试使用独立的 DAOZAI_DATA_DIR 和示例配置。生成试用安装包时使用 installer/dock-preview.nsi，按 installer/payload.txt 核对文件。MANIFEST 是针对各已安装文件的 NSIS 卸载指令清单，PAYLOAD_DIR 是已核对的便携目录，OUTPUT_EXE 是安装包路径。

## 参考边界

依据用户提供的 Glass Dock 2.1.2 安装包静态信息和[官方展示](https://github.com/Nixouuu/glass-dock/tree/v2.1.2)，以 Jino 原生窗口、灵动岛共享材质和现有系统接口独立实现。没有整合第三方可执行程序。保留 Jino 的开始菜单、应用管理、多屏设置和音乐卡。没有移植 Glass Dock 专属的桌面场景、在线歌词或音乐视频服务、独立玻璃折射和模糊数值调节、系统任务栏替换或单独 Windows 键接管。

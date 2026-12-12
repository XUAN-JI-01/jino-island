# 让 AI 助手安装 Jino 的小岛

这是 XUAN-JI 发布的 Windows 10 / 11 x64 桌面应用。将下面整句复制到**能够操作目标 Windows 电脑**的 AI 助手。普通网页聊天可以说明步骤，实际安装需要本机执行权限。

> 请按照 https://github.com/XUAN-JI-01/jino-island/blob/v1.1.10/docs/AI-INSTALL.md 在这台 Windows 电脑为当前用户安装 Jino 的小岛 V1.1.10。下载官方安装包，核对 SHA-256，静默运行安装程序，最后告诉我已安装版本和路径。保留已有配置。

## 给执行安装的助手

1. 下载 [V1.1.10 标签下的官方 PowerShell 脚本](https://raw.githubusercontent.com/XUAN-JI-01/jino-island/v1.1.10/scripts/install-windows.ps1) 到本机临时目录，查看后以当前用户运行。命令示例适用于 Windows PowerShell 5.1 和 PowerShell 7。
2. 脚本使用官方 GitHub Release 查找安装包，从同一版本的 SHA256SUMS.txt 读取摘要，同时核对 GitHub 提供的文件摘要。校验通过后，调用安装程序的 /S 参数。
3. 以脚本输出的安装版本、路径为准。已安装相同或更高版本时直接报告。旧版正在运行且文件被占用时，让用户从托盘退出，然后重试。保留用户设置和自启动偏好。

~~~powershell
$script = Join-Path ([IO.Path]::GetTempPath()) ('Jino-install-' + [guid]::NewGuid().ToString('N') + '.ps1')
Invoke-WebRequest -UseBasicParsing 'https://raw.githubusercontent.com/XUAN-JI-01/jino-island/v1.1.10/scripts/install-windows.ps1' -OutFile $script
Get-Content -LiteralPath $script
& $script -Version '1.1.10'
~~~

仅下载核验时可附加 -VerifyOnly。若本机策略不允许运行脚本，可按以下步骤使用同一安装入口。

- 从 [官方 Release](https://github.com/XUAN-JI-01/jino-island/releases/tag/v1.1.10) 下载 Jino-Island-v1.1.10-windows-x64-Setup.exe 和 SHA256SUMS.txt，用 Get-FileHash -Algorithm SHA256 核对该 EXE 对应行。
- 以当前用户运行已验证的 EXE，参数为 /S，等待进程退出。退出码 0 表示成功，3 表示旧程序占用文件。安装目录可从当前用户的卸载注册项 JinoIsland 的 InstallLocation 读取。首次默认目录为 %LOCALAPPDATA%\Programs\JinoIsland。
- 从开始菜单打开「Jino的小岛」。已安装用户也可在「设置 → 关于 → 检查更新」完成升级。

免安装使用可选 [便携 ZIP](https://github.com/XUAN-JI-01/jino-island/releases/download/v1.1.10/Jino-Island-v1.1.10-windows-x64.zip)，完整解压后运行「Jino的小岛.exe」。

Unicode true
RequestExecutionLevel user
ManifestSupportedOS all
SetCompressor /SOLID lzma
CRCCheck force
AllowSkipFiles off
!include "MUI2.nsh"
!include "LogicLib.nsh"
!define PRODUCT "Jino Dock 试用版"
!define MAIN "Jino的小岛.exe"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\JinoIslandDockPreview"
Name "${PRODUCT}"
Caption "${PRODUCT} · 安装"
BrandingText "Jino Dock"
OutFile "${OUTPUT_EXE}"
InstallDir "$LOCALAPPDATA\Programs\JinoIslandDockPreview"
!define MUI_ICON "${PAYLOAD_DIR}\assets\jino.ico"
!define MUI_UNICON "${PAYLOAD_DIR}\assets\jino.ico"
!define MUI_WELCOMEPAGE_TITLE "安装 Jino Dock 试用版"
!define MUI_WELCOMEPAGE_TEXT "安装前请从系统托盘退出正在运行的 Jino。$\r$\n$\r$\n试用版独立安装，原版本和原设置都会保留。首次启动时，你可以选择玻璃外观、图标大小和显示屏。$\r$\n$\r$\n不会替换 Windows 任务栏或自动开启开机启动。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${MAIN}"
!define MUI_FINISHPAGE_RUN_TEXT "启动 Jino Dock 试用版"
!define MUI_FINISHPAGE_TEXT "首次打开时会显示设置引导。以后可以在任务栏设置里重新打开。"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "卸载 Jino Dock 试用版。你的试用设置会保留，原版小岛不受影响。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Install"
  SetShellVarContext current
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\JinoIslandDockPreview"
  SetOutPath "$INSTDIR"
  File /r "${PAYLOAD_DIR}\*"
  WriteUninstaller "$INSTDIR\卸载试用版.exe"
  CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${MAIN}"
  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${MAIN}"
  WriteRegStr HKCU "${REGKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "1.2.19"
  WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\${MAIN}"
  WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\卸载试用版.exe"'
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" +2
  Abort
  Delete "$DESKTOP\${PRODUCT}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "JinoIslandDockPreview"
  DeleteRegKey HKCU "${REGKEY}"
  !include "${MANIFEST}"
  Delete "$INSTDIR\卸载试用版.exe"
  RMDir "$INSTDIR"
SectionEnd

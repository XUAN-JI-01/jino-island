Unicode true
RequestExecutionLevel user
ManifestSupportedOS all
SetCompressor /SOLID lzma
CRCCheck force
AllowSkipFiles off
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!define PRODUCT "Jino的小岛"
!define UNEXE "卸载Jino的小岛.exe"
!ifndef PAYLOAD_DIR
  !error "Specify /DPAYLOAD_DIR=<absolute portable directory>"
!endif
!ifndef OUTPUT_EXE
  !error "Specify /DOUTPUT_EXE=<absolute output exe>"
!endif
!ifdef QA_SHELL
  !define DESK "${QA_SHELL}\Desktop"
  !define MENU "${QA_SHELL}\Programs\Jino的小岛"
  !define REGKEY "Software\JinoIsland\InstallerQA\Preview2"
!else
  !define DESK "$DESKTOP"
  !define MENU "$SMPROGRAMS\Jino的小岛"
  !define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\JinoIsland"
!endif
!ifdef SIGN_TOOL
  !ifndef SIGN_SHA1
    !error "Specify the publisher certificate thumbprint"
  !endif
  !uninstfinalize '"${SIGN_TOOL}" sign /sha1 ${SIGN_SHA1} /fd SHA256 /td SHA256 /tr https://timestamp.digicert.com "%1"' = 0
!endif

Name "${PRODUCT}"
Caption "${PRODUCT} · 安装"
UninstallCaption "${PRODUCT} · 卸载"
BrandingText "XUAN-JI"
OutFile "${OUTPUT_EXE}"
InstallDir "$LOCALAPPDATA\Programs\JinoIsland"
InstallDirRegKey HKCU "${REGKEY}" "InstallLocation"
VIProductVersion "${FILE_VERSION}"
VIAddVersionKey /LANG=2052 "ProductName" "${PRODUCT}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${DISPLAY_VERSION}"
VIAddVersionKey /LANG=2052 "FileVersion" "${FILE_VERSION}"
VIAddVersionKey /LANG=2052 "FileDescription" "${PRODUCT} Windows x64 安装程序"
VIAddVersionKey /LANG=2052 "CompanyName" "XUAN-JI"
VIAddVersionKey /LANG=2052 "LegalCopyright" "XUAN-JI 及上游贡献者，详见随附许可"
!define MUI_ICON "${PAYLOAD_DIR}\assets\jino.ico"
!define MUI_UNICON "${PAYLOAD_DIR}\assets\jino.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}\wizard.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}\wizard.bmp"
!define MUI_WELCOMEPAGE_TITLE "安装Jino的小岛"
!define MUI_WELCOMEPAGE_TEXT "${DISPLAY_VERSION}$\r$\n$\r$\n在桌面边缘查看会话、消息、音乐和额度。$\r$\n$\r$\n胶囊将安装到当前 Windows 账户，并在桌面和开始菜单创建快捷方式。更新前，请先从托盘退出旧版。"
!insertmacro MUI_PAGE_WELCOME
!define MUI_DIRECTORYPAGE_TEXT_TOP "选择胶囊专用的程序文件夹。设置、待办和本地记录单独保存在当前账户的数据目录。"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Jino的小岛已安装"
!define MUI_FINISHPAGE_TEXT "从桌面或开始菜单打开胶囊。将鼠标移到胶囊上即可展开。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${PRODUCT}.exe"
!define MUI_FINISHPAGE_RUN_TEXT "现在打开Jino的小岛"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "将移除安装的程序、桌面快捷方式和开始菜单项。个人设置、待办、中转站文件和即梦登录状态将保留。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Jino的小岛已卸载"
!define MUI_FINISHPAGE_TEXT "个人数据已保留。以后重新安装可继续使用。"
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  SetShellVarContext current
FunctionEnd
Function un.onInit
  SetShellVarContext current
FunctionEnd

; Windows version resources identify a portable copy even before an uninstaller exists.
Function IsDabaiPortable
  StrCpy $6 0
  IfFileExists "$INSTDIR\${PRODUCT}.exe" 0 portableDone
  System::Call 'version::GetFileVersionInfoSizeW(w "$INSTDIR\${PRODUCT}.exe", *i .r0)i.r1'
  StrCmp $1 0 portableDone
  System::Alloc $1
  Pop $3
  StrCmp $3 0 portableDone
  System::Call 'version::GetFileVersionInfoW(w "$INSTDIR\${PRODUCT}.exe", i 0, i r1, p r3)i.r0'
  StrCmp $0 0 portableFree
  System::Call 'version::VerQueryValueW(p r3, w "\StringFileInfo\080404b0\InternalName", *p .r4, *i .r5)i.r0'
  StrCmp $0 0 portableFree
  System::Call 'kernel32::lstrcmpW(p r4, w "JinoIsland")i.r0'
  StrCmp $0 0 0 portableFree
  System::Call 'version::VerQueryValueW(p r3, w "\StringFileInfo\080404b0\ProductName", *p .r4, *i .r5)i.r0'
  StrCmp $0 0 portableFree
  System::Call 'kernel32::lstrcmpW(p r4, w "${PRODUCT}")i.r0'
  StrCmp $0 0 0 portableFree
  StrCpy $6 1
  portableFree:
  System::Free $3
  portableDone:
FunctionEnd

; Refuse nonempty unrelated directories, including when installing silently.
Function CheckFolder
  StrCpy $2 1
  Call IsDabaiPortable
  StrCmp $6 1 done
  ; A damaged registered installation may be missing its main executable.
  IfFileExists "$INSTDIR\${UNEXE}" 0 checkContents
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  StrCmp $0 "" checkContents
  GetFullPathName $0 "$0"
  GetFullPathName $1 "$INSTDIR"
  StrCmp $0 $1 done
  checkContents:
  ClearErrors
  FindFirst $0 $1 "$INSTDIR\*"
  IfErrors done
  scan:
  StrCmp $1 "." next
  StrCmp $1 ".." next
  StrCpy $2 0
  Goto close
  next:
  FindNext $0 $1
  IfErrors close scan
  close:
  FindClose $0
  done:
FunctionEnd
!macro CheckDestination
  Call CheckFolder
  StrCmp $2 1 checkedTarget
  MessageBox MB_ICONSTOP|MB_OK "此文件夹已有其他文件。请为胶囊选择一个新的专用文件夹。" /SD IDOK
  SetErrorLevel 2
  Abort
  checkedTarget:
!macroend
Function .onVerifyInstDir
  Call CheckFolder
  StrCmp $2 1 done
  Abort
  done:
FunctionEnd
!macro EnsureClosed
  IfFileExists "$INSTDIR\${PRODUCT}.exe" 0 ready
  StrCpy $2 0
  retryClose:
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${PRODUCT}.exe", i 0x40000000, i 7, p 0, i 3, i 0, p 0)p.r0'
  StrCmp $0 -1 0 closeHandle
  IntOp $2 $2 + 1
  IntCmp $2 5 prompt wait prompt
  wait:
  Sleep 200
  Goto retryClose
  prompt:
  MessageBox MB_ICONEXCLAMATION|MB_RETRYCANCEL "请从系统托盘退出Jino的小岛，再点「重试」。" /SD IDCANCEL IDRETRY retryClose
  SetErrorLevel 3
  Abort
  closeHandle:
  System::Call 'kernel32::CloseHandle(p r0)'
  ready:
!macroend

; The same manifest drives installation and uninstallation.
!macro Payload action
  !insertmacro ${action} "" "${PRODUCT}.exe"
  !insertmacro ${action} "" "daozai-codex-adapter.exe"
  !insertmacro ${action} "" "使用说明.md"
  !insertmacro ${action} "" "会话与消息.md"
  !insertmacro ${action} "" "CHANGELOG.md"
  !insertmacro ${action} "" "LICENSE"
  !insertmacro ${action} "" "PRIVACY.md"
  !insertmacro ${action} "" "THIRD_PARTY_NOTICES.txt"
  !insertmacro ${action} "\assets" "jino.ico"
  !insertmacro ${action} "\assets" "jino-mark.png"
  !insertmacro ${action} "\assets\desk-lucide" "LICENSE"
  !insertmacro ${action} "\assets\device-icons" "LICENSE.txt"
  !insertmacro ${action} "\integrations\doubao" "README.md"
  !insertmacro ${action} "\integrations\doubao" "island_events.py"
!macroend
!macro InstallFile dir name
  SetOutPath "$INSTDIR${dir}"
  File "${PAYLOAD_DIR}${dir}\${name}"
!macroend
!macro RemoveFile dir name
  Delete "$INSTDIR${dir}\${name}"
!macroend
Section "胶囊"
  !insertmacro CheckDestination
  !insertmacro EnsureClosed
  !insertmacro Payload InstallFile
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\${UNEXE}"
  CreateDirectory "${MENU}"
  CreateShortcut "${DESK}\${PRODUCT}.lnk" "$INSTDIR\${PRODUCT}.exe"
  CreateShortcut "${MENU}\${PRODUCT}.lnk" "$INSTDIR\${PRODUCT}.exe"
  CreateShortcut "${MENU}\${UNEXE}.lnk" "$INSTDIR\${UNEXE}"
  WriteRegStr HKCU "${REGKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "${PACKAGE_VERSION}"
  WriteRegStr HKCU "${REGKEY}" "Publisher" "XUAN-JI"
  WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\${PRODUCT}.exe,0"
  WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\${UNEXE}"'
  WriteRegStr HKCU "${REGKEY}" "QuietUninstallString" '"$INSTDIR\${UNEXE}" /S'
  WriteRegStr HKCU "${REGKEY}" "URLInfoAbout" "https://github.com/XUAN-JI-01/jino-island"
  WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
  SectionGetSize 0 $1
  WriteRegDWORD HKCU "${REGKEY}" "EstimatedSize" $1
SectionEnd
Section "Uninstall"
  !insertmacro EnsureClosed
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 programFiles
  Delete "${DESK}\${PRODUCT}.lnk"
  Delete "${MENU}\${PRODUCT}.lnk"
  Delete "${MENU}\${UNEXE}.lnk"
  RMDir "${MENU}"
  DeleteRegKey HKCU "${REGKEY}"
  programFiles:
  !insertmacro Payload RemoveFile
  Delete "$INSTDIR\${UNEXE}"
  RMDir "$INSTDIR\integrations\doubao"
  RMDir "$INSTDIR\integrations"
  RMDir "$INSTDIR\assets\desk-lucide"
  RMDir "$INSTDIR\assets\device-icons"
  RMDir "$INSTDIR\assets"
  RMDir "$INSTDIR"
SectionEnd

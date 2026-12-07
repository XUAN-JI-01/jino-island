Unicode true
RequestExecutionLevel user
ManifestSupportedOS all
SetCompressor lzma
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
!ifndef SETUP_UI
  !define SETUP_UI "${__FILEDIR__}\..\dist\JinoSetupUI.exe"
!endif
Var ProgressHandle
!ifdef QA_SHELL
  !define RUNKEY "Software\JinoIsland\InstallerQA\Preview2\Run"
  !define DESK "${QA_SHELL}\Desktop"
  !define MENU "${QA_SHELL}\Programs\Jino的小岛"
  !define REGKEY "Software\JinoIsland\InstallerQA\Preview2"
!else
  !define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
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
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}\wizard.bmp"
Page instfiles
!define MUI_UNCONFIRMPAGE_TEXT_TOP "将移除安装的程序、桌面快捷方式和开始菜单项。个人设置、待办、中转站文件和即梦登录状态将保留。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Jino的小岛已卸载"
!define MUI_FINISHPAGE_TEXT "个人数据已保留。以后重新安装可继续使用。"
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  SetShellVarContext current
  IfSilent worker
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=JinoSetupUI.exe "${SETUP_UI}"
  SetRegView 64
  ReadRegStr $0 HKCU "${RUNKEY}" "JinoIsland"
  StrCmp $0 "" 0 +3
  StrCpy $0 0
  Goto show
  StrCpy $0 1
  show:
  ClearErrors
  ExecWait '"$PLUGINSDIR\JinoSetupUI.exe" "$EXEPATH" "$INSTDIR\." "$0"' $1
  IfErrors 0 +3
  MessageBox MB_ICONSTOP|MB_OK "无法打开安装界面，请确认 Windows 的 .NET Framework 4.x 可用。"
  StrCpy $1 1
  SetErrorLevel $1
  Quit
  worker:
  ReadEnvStr $0 "JINO_INSTALL_PROGRESS"
  StrCmp $0 "" done
  System::Call 'kernel32::OpenSemaphoreW(i 2, i 0, w r0) p .r1'
  StrCpy $ProgressHandle $1
  done:
FunctionEnd

!macro Advance amount
  ${If} $ProgressHandle P<> 0
    System::Call 'kernel32::ReleaseSemaphore(p $ProgressHandle, i ${amount}, p 0)'
  ${EndIf}
!macroend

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
  !insertmacro Advance 6
!macroend
!macro RemoveFile dir name
  Delete "$INSTDIR${dir}\${name}"
!macroend
Section "胶囊"
  !insertmacro CheckDestination
  !insertmacro EnsureClosed
  !insertmacro Advance 5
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
  !insertmacro Advance 6
  ${If} $ProgressHandle P<> 0
    SetRegView 64
    ReadEnvStr $0 "JINO_INSTALL_STARTUP"
    ${If} $0 == "1"
      WriteRegStr HKCU "${RUNKEY}" "JinoIsland" '"$INSTDIR\${PRODUCT}.exe"'
    ${ElseIf} $0 == "0"
      DeleteRegValue HKCU "${RUNKEY}" "JinoIsland"
    ${EndIf}
    SetRegView 32
  ${EndIf}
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
  SetRegView 64
  ReadRegStr $0 HKCU "${RUNKEY}" "JinoIsland"
  ${If} $0 == '"$INSTDIR\${PRODUCT}.exe"'
    DeleteRegValue HKCU "${RUNKEY}" "JinoIsland"
  ${EndIf}
  SetRegView 32
  !insertmacro Payload RemoveFile
  Delete "$INSTDIR\${UNEXE}"
  RMDir "$INSTDIR\integrations\doubao"
  RMDir "$INSTDIR\integrations"
  RMDir "$INSTDIR\assets\desk-lucide"
  RMDir "$INSTDIR\assets\device-icons"
  RMDir "$INSTDIR\assets"
  RMDir "$INSTDIR"
SectionEnd

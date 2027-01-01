Unicode true
ManifestSupportedOS all
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"

!define APP "Voxorb 方星"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Voxorb"
!define SAVE_ARGS '--save $\"$INSTDIR\saves\voyages.json$\"'
Name "${APP}"
OutFile "..\..\target\dist\Voxorb-${VERSION}-Windows-x64-Setup.exe"
InstallDir "$LOCALAPPDATA\Voxorb"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Voxorb contributors (GPL-3.0-only)"

!define MUI_ICON "voxorb.ico"
!define MUI_WELCOMEPAGE_TITLE "安装 ${APP} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "游戏将安装到当前用户的本地目录，并在桌面和开始菜单创建快捷方式。$\r$\n$\r$\n更新前请先退出游戏。升级和卸载都会保留存档。$\r$\n$\r$\n请使用支持 Vulkan 或 DirectX 12 的显卡驱动。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\voxorb.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS '${SAVE_ARGS}'
!define MUI_FINISHPAGE_RUN_TEXT "启动 ${APP}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
    ${IfNot} ${AtLeastWin10}
    ${OrIfNot} ${IsNativeAMD64}
        MessageBox MB_ICONSTOP "请使用 Windows 10 或更高版本的 x64 电脑。" /SD IDOK
        Abort
    ${EndIf}
FunctionEnd

Section "Voxorb"
    SetOutPath "$INSTDIR"
    File "..\..\target\packaging\voxorb.exe"
    File "/oname=LICENSE.txt" "..\..\LICENSE"
    File "..\..\target\packaging\THIRD-PARTY.txt"
    File "..\..\target\packaging\source.zip"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\voxorb.exe" '${SAVE_ARGS}'
    CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\voxorb.exe" '${SAVE_ARGS}'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\voxorb.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    ; Windows can briefly hold the image open just after the window closes.
    StrCpy $0 10
    ${Do}
        ClearErrors
        Delete "$INSTDIR\voxorb.exe"
        ${IfNot} ${Errors}
            ${Break}
        ${EndIf}
        IntOp $0 $0 - 1
        Sleep 250
    ${LoopUntil} $0 = 0
    ${If} $0 = 0
        MessageBox MB_ICONSTOP "无法删除游戏文件，请先退出游戏再卸载。" /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    Delete "$SMPROGRAMS\${APP}.lnk"
    Delete "$DESKTOP\${APP}.lnk"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\THIRD-PARTY.txt"
    Delete "$INSTDIR\source.zip"
    Delete "$INSTDIR\Uninstall.exe"
    ; Never remove saves or files the player added.
    RMDir "$INSTDIR"
SectionEnd

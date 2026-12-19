; Per-user installer of the Slint launcher. It replaces the NSIS installer that the Tauri bundler wrote and keeps
; everything the 0.1.x updater and the old installs rely on: the install folder, the uninstall entry, the shortcuts,
; the /P /UPDATE /R /ARGS arguments of the updater and uninstall.exe. Built by tools/package-launcher-slint.py.
; Defines from the build script: VERSION, VERSION_QUAD, OUT_FILE, ICON, FILES_INC, UNFILES_INC, UNLOCK_INC.
; A Dev build also defines DEV, PRODUCT and IDENTIFIER: it installs next to the normal app, never touches or migrates
; the old "Mako Client" install and never stops a running normal launcher.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"

!ifndef PRODUCT
  !define PRODUCT "Mako Launcher"
!endif
!define PUBLISHER "Mako Client"
!define MAIN_EXE "mako-launcher.exe"
!ifndef IDENTIFIER
  !define IDENTIFIER "eu.makomc.launcher"
!endif
!define MANUKEY "Software\${PUBLISHER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCT}"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
!define OLDUNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Mako Client"
!define OLDMANUPRODUCTKEY "Software\Mako Client\Mako Client"

Name "${PRODUCT}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\${PRODUCT}"
InstallDirRegKey HKCU "${MANUPRODUCTKEY}" ""
RequestExecutionLevel user
BrandingText "${PUBLISHER}"

VIProductVersion "${VERSION_QUAD}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright © 2026 ${PUBLISHER}"
VIAddVersionKey "FileDescription" "${PRODUCT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

Var PassiveMode
Var UpdateMode
Var RelaunchMode
Var LaunchArgs
Var DeleteDataBox
Var DeleteDataState

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchLauncher
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create a desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
UninstPage custom un.DataPage un.DataPageLeave
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

!insertmacro GetParameters
!insertmacro GetOptions
!insertmacro un.GetParameters
!insertmacro un.GetOptions

; Splits the command line: the text after /ARGS is the arguments for the launcher, the rest holds the flags.
!macro SplitCommandLine un
  Function ${un}SplitCommandLine
    ${${un}GetParameters} $0
    StrLen $2 $0
    StrCpy $1 0
    ${Do}
      ${If} $1 >= $2
        StrCpy $LaunchArgs ""
        Return
      ${EndIf}
      StrCpy $3 $0 5 $1
      ${If} $3 == "/ARGS"
        StrCpy $LaunchArgs $0 "" $1
        StrCpy $LaunchArgs $LaunchArgs "" 5
        StrCpy $0 $0 $1
        Return
      ${EndIf}
      IntOp $1 $1 + 1
    ${Loop}
  FunctionEnd
!macroend
!insertmacro SplitCommandLine ""
!insertmacro SplitCommandLine "un."

Function .onInit
  Call SplitCommandLine
  ClearErrors
  ${GetOptions} $0 "/P" $1
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
    SetAutoClose true
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/R" $1
  ${IfNot} ${Errors}
    StrCpy $RelaunchMode 1
  ${EndIf}
FunctionEnd

Function SkipIfPassive
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
FunctionEnd

; Waits until the program file can be written (the old launcher has exited), as the old installer did.
Function WaitUnlocked
  Exch $R0
  Push $R1
  Push $R2
  ${IfNot} ${FileExists} $R0
    Goto done
  ${EndIf}
  StrCpy $R1 0
  ${Do}
    ClearErrors
    FileOpen $R2 $R0 a
    ${IfNot} ${Errors}
      FileClose $R2
      Goto done
    ${EndIf}
    IntOp $R1 $R1 + 1
    ${If} $R1 > 40
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${PRODUCT} or the game is still running. Close it, then choose Retry." /SD IDCANCEL IDRETRY retry
      Abort "A program file is in use."
      retry:
      StrCpy $R1 0
    ${EndIf}
    Sleep 500
  ${Loop}
  done:
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

!ifndef DEV
; Removes the per-user "Mako Client" install of the first 0.1.x builds, which used another name and folder.
Function RemoveOldInstall
  ReadRegStr $2 HKCU "${OLDUNINSTKEY}" "DisplayName"
  ${If} $2 == "Mako Client"
    ReadRegStr $1 HKCU "${OLDUNINSTKEY}" "InstallLocation"
    ${If} $1 == ""
      ReadRegStr $1 HKCU "${OLDMANUPRODUCTKEY}" ""
    ${EndIf}
    StrCpy $0 $1 1
    ${If} $0 == '"'
      StrLen $0 $1
      IntOp $0 $0 - 2
      StrCpy $1 $1 $0 1
    ${EndIf}
    ${If} $1 != ""
    ${AndIf} $1 != $INSTDIR
      ${If} ${FileExists} "$1\uninstall.exe"
        ExecWait '"$1\uninstall.exe" /S _?=$1'
        Delete "$1\uninstall.exe"
      ${EndIf}
      ${If} ${FileExists} "$1\${MAIN_EXE}"
        RMDir /r "$1"
      ${Else}
        RMDir "$1"
      ${EndIf}
    ${EndIf}
    Delete "$SMPROGRAMS\Mako Client.lnk"
    Delete "$DESKTOP\Mako Client.lnk"
    DeleteRegKey HKCU "${OLDUNINSTKEY}"
    DeleteRegKey HKCU "${OLDMANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "Software\Mako Client"
  ${EndIf}
FunctionEnd
!endif

Function CreateDesktopShortcut
  CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${MAIN_EXE}"
FunctionEnd

Function LaunchLauncher
  Exec '"$INSTDIR\${MAIN_EXE}" $LaunchArgs'
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"
!ifndef DEV
  ${If} $UpdateMode = 1
    nsExec::Exec 'taskkill /F /IM "${MAIN_EXE}"'
    Pop $0
  ${EndIf}
!endif
  !include "${UNLOCK_INC}"
  SetOverwrite on
  !include "${FILES_INC}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${MANUPRODUCTKEY}" "" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\${MAIN_EXE}"'
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${MAIN_EXE}"
  ; A silent install gets the desktop shortcut, an update keeps the player's choice, an interactive install
  ; asks on the finish page.
  ${If} $UpdateMode = 1
    ${If} ${FileExists} "$DESKTOP\${PRODUCT}.lnk"
      Call CreateDesktopShortcut
    ${EndIf}
  ${ElseIf} ${Silent}
    Call CreateDesktopShortcut
  ${ElseIf} $PassiveMode = 1
    Call CreateDesktopShortcut
  ${EndIf}
!ifndef DEV
  Call RemoveOldInstall
!endif
SectionEnd

Function .onInstSuccess
  ${If} $RelaunchMode = 1
    Call LaunchLauncher
  ${EndIf}
FunctionEnd

Function un.onInit
  Call un.SplitCommandLine
  ClearErrors
  ${un.GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ClearErrors
  ${un.GetOptions} $0 "/DELETEAPPDATA" $1
  ${IfNot} ${Errors}
    StrCpy $DeleteDataState ${BST_CHECKED}
  ${EndIf}
FunctionEnd

Function un.DataPage
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateCheckbox} 0 20u 100% 12u "Delete the application data (settings, accounts, mods and logs)"
  Pop $DeleteDataBox
  ${NSD_SetState} $DeleteDataBox $DeleteDataState
  nsDialogs::Show
FunctionEnd

Function un.DataPageLeave
  ${NSD_GetState} $DeleteDataBox $DeleteDataState
FunctionEnd

Section "Uninstall"
!ifndef DEV
  nsExec::Exec 'taskkill /F /IM "${MAIN_EXE}"'
  Pop $0
!endif
  RMDir /r "$INSTDIR\.mako-update"
  !include "${UNFILES_INC}"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTKEY}"
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
  ${EndIf}
  ${If} $DeleteDataState = ${BST_CHECKED}
    RMDir /r "$APPDATA\${IDENTIFIER}"
    RMDir /r "$LOCALAPPDATA\${IDENTIFIER}"
  ${EndIf}
SectionEnd

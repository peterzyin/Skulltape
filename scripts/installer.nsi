; Built by scripts\package.ps1 from out\app. For one user, so it needs no administrator.
; Skulltape updates itself with `/S /UPDATE /D=<its folder>`, see src-tauri\src\update.rs. It goes on while this unpacks,
; and may end this when it is asked to quit. If anything goes wrong, the old version stays and is started again.
Unicode true
!include LogicLib.nsh
!include MUI2.nsh
!include FileFunc.nsh

; A test sets both to something else, and then shares nothing with a real installation.
!ifndef NAME
  !define NAME "Skulltape"
  !define ID "io.github.peterzyin.skulltape" ; "identifier" in tauri.conf.json
!endif
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!define TOAST "Software\Classes\AppUserModelId\${ID}"
!define WEBVIEW "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${NAME}"
OutFile "${ROOT}\out\${NAME}-${VERSION}-setup.exe"
; Fixed, because uninstalling deletes this whole folder.
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Skulltape"
VIAddVersionKey FileDescription "Skulltape setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright "GPL-3.0-only"

!define MUI_ICON "${ROOT}\src-tauri\icons\icon.ico"
!define MUI_UNICON "${ROOT}\src-tauri\icons\icon.ico"
!define MUI_WELCOMEPAGE_TITLE "Install Skulltape"
!define MUI_WELCOMEPAGE_TEXT "Automatic clips of your CS2 rounds.$\r$\n$\r$\nInstalls for your Windows account only."
!define MUI_FINISHPAGE_RUN "$INSTDIR\skulltape.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Skulltape"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Your clips and settings are kept. Everything else is removed."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updating ; 1 with /UPDATE
Var NewFiles ; where the files go first
Var Size ; of them, in KB
Var Cli ; where these two are during an update
Var Runtime

; A file in use can be moved, but not replaced or deleted.
!macro MOVE_AWAY FILE TO
  StrCpy ${TO} ""
  ${If} ${FileExists} "$INSTDIR\${FILE}"
    GetTempFileName ${TO}
    Delete ${TO}
    Rename "$INSTDIR\${FILE}" ${TO}
  ${EndIf}
!macroend

!macro MOVE_BACK FILE FROM
  ${If} ${FROM} != ""
    Rename ${FROM} "$INSTDIR\${FILE}"
  ${EndIf}
!macroend

; Saves the round being recorded and ends the app. Its files cannot be replaced before that.
!macro QUIT
  ${If} ${FileExists} "$INSTDIR\skulltape.exe"
    DetailPrint "Closing Skulltape"
    nsExec::Exec '"$INSTDIR\skulltape.exe" --quit'
    Pop $0
    StrCpy $1 0
    ${Do}
      ClearErrors
      FileOpen $0 "$INSTDIR\skulltape.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${ExitDo}
      ${EndIf}
      Sleep 500
      IntOp $1 $1 + 1
      ${If} $1 > 60
        MessageBox MB_OK|MB_ICONEXCLAMATION "Skulltape is still running. Quit it from its icon beside the clock, then try again." /SD IDOK
        Abort
      ${EndIf}
    ${Loop}
  ${EndIf}
  ; An AI agent may keep skulltape-cli running.
  !insertmacro MOVE_AWAY "skulltape-cli.exe" $Cli
  !insertmacro MOVE_AWAY "vcruntime140.dll" $Runtime
!macroend

; What is still in use stays in the folder for temporary files.
!macro FORGET_MOVED
  ${If} $Cli != ""
    Delete $Cli
  ${EndIf}
  ${If} $Runtime != ""
    Delete $Runtime
  ${EndIf}
!macroend

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
  ${AndIf} ${FileExists} "$INSTDIR\uninstall.exe"
    StrCpy $Updating 1
  ${EndIf}
FunctionEnd

; The new files are complete in $NewFiles. Two renames put them in place, so there is hardly a moment without a program.
Function SwapFolders
  ; Or this folder would be in use by us.
  SetOutPath "$TEMP"
  StrCpy $1 0
  ${Do}
    ClearErrors
    Rename "$INSTDIR" "$INSTDIR.old"
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    ; Programs that Skulltape had started may need a moment to end.
    Sleep 500
    IntOp $1 $1 + 1
    ${If} $1 > 30
      Abort
    ${EndIf}
  ${Loop}
  ClearErrors
  Rename "$NewFiles" "$INSTDIR"
  ${If} ${Errors}
    Abort
  ${EndIf}
  RMDir /r "$INSTDIR.old"
FunctionEnd

Function .onInstSuccess
  ${If} $Updating == 1
    Exec '"$INSTDIR\skulltape.exe"'
  ${EndIf}
FunctionEnd

; Also after an Abort, and when a file could not be written.
Function .onInstFailed
  ${If} $Updating == 1
    SetOutPath "$TEMP"
    ${IfNot} ${FileExists} "$INSTDIR\skulltape.exe"
      Rename "$INSTDIR.old" "$INSTDIR"
    ${EndIf}
    !insertmacro MOVE_BACK "skulltape-cli.exe" $Cli
    !insertmacro MOVE_BACK "vcruntime140.dll" $Runtime
    RMDir /r "$NewFiles"
    SetOutPath "$INSTDIR"
    Exec '"$INSTDIR\skulltape.exe" --update-failed'
  ${EndIf}
FunctionEnd

Section
  ${If} $Updating == 1
    StrCpy $NewFiles "$INSTDIR.new"
    ; From an update that was cut short.
    RMDir /r "$NewFiles"
    RMDir /r "$INSTDIR.old"
  ${Else}
    StrCpy $NewFiles "$INSTDIR"
    !insertmacro QUIT
    !insertmacro FORGET_MOVED
    ; Files of an older version that the new one does not have.
    ${If} ${FileExists} "$INSTDIR\uninstall.exe"
      RMDir /r "$INSTDIR"
    ${EndIf}
  ${EndIf}
  ClearErrors
  SetOutPath "$NewFiles"
  File /r "${ROOT}\out\app\*"
  WriteUninstaller "$NewFiles\uninstall.exe"
  ${If} $Updating == 1
  ${AndIf} ${Errors}
    Abort
  ${EndIf}
  ; Takes seconds, so it comes before Skulltape has to close.
  ${GetSize} "$NewFiles" "/S=0K" $Size $1 $2
  ${If} $Updating == 1
    !insertmacro QUIT
    Call SwapFolders
    !insertmacro FORGET_MOVED
    SetOutPath "$INSTDIR"
  ${EndIf}
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\skulltape.exe"

  ; The name and icon on our notifications.
  WriteRegStr HKCU "${TOAST}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${TOAST}" "IconUri" "$INSTDIR\icon.png"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\skulltape.exe"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  IntFmt $0 "0x%08X" $Size
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" "$0"

  ; Part of Windows 11, and of nearly every Windows 10.
  SetRegView 32
  ReadRegStr $0 HKLM "Software\${WEBVIEW}" "pv"
  SetRegView lastused
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\${WEBVIEW}" "pv"
  ${EndIf}
  ${If} $0 == ""
    MessageBox MB_OK|MB_ICONINFORMATION "Skulltape needs Microsoft Edge WebView2, which this PC does not have. Install it from microsoft.com/edge/webview2 before you start Skulltape." /SD IDOK
  ${EndIf}
SectionEnd

Section Uninstall
  !insertmacro QUIT
  !insertmacro FORGET_MOVED
  nsExec::Exec '"$INSTDIR\skulltape.exe" --remove-cs2-config'
  Pop $0
  ${If} $0 != 0
    DetailPrint "The config file in the CS2 folder could not be removed."
  ${EndIf}
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${NAME}"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "${TOAST}"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  ; What the window and playback keep, but no clips and no settings.
  RMDir /r "$LOCALAPPDATA\${ID}"
  RMDir /r "$LOCALAPPDATA\${NAME}\cache"
  RMDir "$LOCALAPPDATA\${NAME}"
  RMDir /r "$INSTDIR"
  ; From an update that was cut short.
  RMDir /r "$INSTDIR.new"
  RMDir /r "$INSTDIR.old"
SectionEnd

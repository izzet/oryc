!include WinMessages.nsh
!define SSHPDF_PATH_SCRIPT "${__FILEDIR__}\user-path.ps1"
!define SSHPDF_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SSHPDF"

Var OrycMigrating

!macro NSIS_HOOK_PREINSTALL
  !if "${PRODUCTNAME}" == "Oryc"
  ReadRegStr $0 HKCU "${UNINSTKEY}" "InstallLocation"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "${SSHPDF_UNINSTALL_KEY}" "InstallLocation"
    ${If} $0 != ""
      ; Tauri stores InstallLocation with enclosing quotes.
      StrCpy $1 $0 1
      ${If} $1 == '$\"'
        StrCpy $0 $0 -1 1
      ${EndIf}
      ${If} ${FileExists} "$0\${MAINBINARYNAME}.exe"
      ${AndIf} ${FileExists} "$0\uninstall.exe"
        StrCpy $INSTDIR $0
        SetOutPath $INSTDIR
        StrCpy $OrycMigrating 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
  !endif
!macroend

!macro SSHPDF_USER_PATH operation
  InitPluginsDir
  File /oname=$PLUGINSDIR\sshpdf-user-path.ps1 "${SSHPDF_PATH_SCRIPT}"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\sshpdf-user-path.ps1" -Operation ${operation} -InstallDirectory "$INSTDIR"'
  Pop $0
  ${If} $0 == 0
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=1000
  ${Else}
    DetailPrint "Could not update the user PATH for Oryc (result: $0)."
    MessageBox MB_OK|MB_ICONEXCLAMATION "Setup could not update your user PATH. See the installer details." /SD IDOK
    SetErrorLevel 2
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro SSHPDF_USER_PATH Add
  ${If} $OrycMigrating == 1
  ${AndIf} $0 == 0
    ; The new uninstaller owns this directory now. Keep existing taskbar pins.
    DeleteRegKey HKCU "${SSHPDF_UNINSTALL_KEY}"
    !insertmacro IsShortcutTarget "$SMPROGRAMS\SSHPDF.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 == 1
      Delete "$SMPROGRAMS\SSHPDF.lnk"
    ${EndIf}
    !insertmacro IsShortcutTarget "$DESKTOP\SSHPDF.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 == 1
      Delete "$DESKTOP\SSHPDF.lnk"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro SSHPDF_USER_PATH Remove
  ${EndIf}
!macroend

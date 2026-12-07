!include WinMessages.nsh
!include "${__FILEDIR__}\open-with.nsh"
!define ORYC_PATH_SCRIPT "${__FILEDIR__}\user-path.ps1"
!define ORYC_BRIDGE_SCRIPT "${__FILEDIR__}\bridge.ps1"

!macro ORYC_USER_PATH operation
  InitPluginsDir
  File /oname=$PLUGINSDIR\oryc-user-path.ps1 "${ORYC_PATH_SCRIPT}"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\oryc-user-path.ps1" -Operation ${operation} -InstallDirectory "$INSTDIR"'
  Pop $0
  ${If} $0 == 0
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=1000
  ${Else}
    DetailPrint "Could not update the user PATH for Oryc (result: $0)."
    MessageBox MB_OK|MB_ICONEXCLAMATION "Setup could not update your user PATH. See the installer details." /SD IDOK
    SetErrorLevel 2
  ${EndIf}
!macroend

!macro ORYC_BRIDGE operation
  InitPluginsDir
  File /oname=$PLUGINSDIR\oryc-bridge.ps1 "${ORYC_BRIDGE_SCRIPT}"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\oryc-bridge.ps1" -Operation ${operation} -InstallDirectory "$INSTDIR"'
  Pop $0
  ${If} $0 <> 0
    DetailPrint "Could not configure Oryc Bridge (${operation}, result: $0)."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro ORYC_BRIDGE Stop
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro ORYC_REGISTER_OPEN_WITH
  !insertmacro ORYC_USER_PATH Add
  !insertmacro ORYC_BRIDGE Install
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro ORYC_BRIDGE Stop
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro ORYC_UNREGISTER_OPEN_WITH
    !insertmacro ORYC_USER_PATH Remove
    !insertmacro ORYC_BRIDGE Uninstall
    RmDir /r "$LOCALAPPDATA\Oryc\runtime"
    RmDir "$LOCALAPPDATA\Oryc"
    RmDir /r "$INSTDIR\runtime"
    RmDir "$INSTDIR"
  ${EndIf}
!macroend

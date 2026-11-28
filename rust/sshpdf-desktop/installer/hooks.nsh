!include WinMessages.nsh
!define SSHPDF_PATH_SCRIPT "${__FILEDIR__}\user-path.ps1"

!macro SSHPDF_USER_PATH operation
  InitPluginsDir
  File /oname=$PLUGINSDIR\sshpdf-user-path.ps1 "${SSHPDF_PATH_SCRIPT}"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\sshpdf-user-path.ps1" -Operation ${operation} -InstallDirectory "$INSTDIR"'
  Pop $0
  ${If} $0 == 0
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=1000
  ${Else}
    DetailPrint "Could not update the user PATH for SSHPDF (result: $0)."
    MessageBox MB_OK|MB_ICONEXCLAMATION "Setup could not update your user PATH. See the installer details." /SD IDOK
    SetErrorLevel 2
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro SSHPDF_USER_PATH Add
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro SSHPDF_USER_PATH Remove
  ${EndIf}
!macroend

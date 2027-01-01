!define ORYC_CLASSES "Software\Classes"
!define ORYC_APPLICATION "${ORYC_CLASSES}\Applications\oryc-desktop.exe"
!define ORYC_OPEN_COMMAND '"$INSTDIR\oryc-desktop.exe" --open-from-explorer "%1"'

!macro ORYC_FILE_TYPES apply
  !insertmacro ${apply} ".pdf" "Oryc.Pdf"
  !insertmacro ${apply} ".md" "Oryc.Markdown"
  !insertmacro ${apply} ".markdown" "Oryc.Markdown"
  !insertmacro ${apply} ".png" "Oryc.Image"
  !insertmacro ${apply} ".jpg" "Oryc.Image"
  !insertmacro ${apply} ".jpeg" "Oryc.Image"
  !insertmacro ${apply} ".webp" "Oryc.Image"
  !insertmacro ${apply} ".svg" "Oryc.Image"
  !insertmacro ${apply} ".mmd" "Oryc.Image"
  !insertmacro ${apply} ".mermaid" "Oryc.Image"
!macroend

!macro ORYC_REGISTER_HANDLER progid description icon
  WriteRegStr HKCU "${ORYC_CLASSES}\${progid}" "" "${description}"
  WriteRegNone HKCU "${ORYC_CLASSES}\${progid}" "AllowSilentDefaultTakeOver"
  WriteRegStr HKCU "${ORYC_CLASSES}\${progid}\DefaultIcon" "" '"$INSTDIR\oryc-desktop.exe",${icon}'
  WriteRegStr HKCU "${ORYC_CLASSES}\${progid}\shell\open\command" "" '${ORYC_OPEN_COMMAND}'
!macroend

!macro ORYC_ADD_EXTENSION ext progid
  WriteRegNone HKCU "${ORYC_CLASSES}\${ext}\OpenWithProgids" "${progid}"
  WriteRegNone HKCU "${ORYC_APPLICATION}\SupportedTypes" "${ext}"
!macroend

!macro ORYC_REMOVE_EXTENSION ext progid
  DeleteRegValue HKCU "${ORYC_CLASSES}\${ext}\OpenWithProgids" "${progid}"
  DeleteRegKey /ifempty HKCU "${ORYC_CLASSES}\${ext}\OpenWithProgids"
!macroend

!macro ORYC_NOTIFY_ASSOCIATIONS
  ; SHCNE_ASSOCCHANGED with SHCNF_FLUSH.
  System::Call 'shell32::SHChangeNotify(i, i, p, p) (0x08000000, 0x1000, 0, 0)'
!macroend

!macro ORYC_REGISTER_OPEN_WITH
  ; Icon indices match the embedded groups in build.rs.
  !insertmacro ORYC_REGISTER_HANDLER "Oryc.Pdf" "Oryc PDF" 1
  !insertmacro ORYC_REGISTER_HANDLER "Oryc.Markdown" "Oryc Markdown" 2
  !insertmacro ORYC_REGISTER_HANDLER "Oryc.Image" "Oryc image" 3
  WriteRegStr HKCU "${ORYC_APPLICATION}" "FriendlyAppName" "Oryc"
  WriteRegStr HKCU "${ORYC_APPLICATION}\shell\open\command" "" '${ORYC_OPEN_COMMAND}'
  !insertmacro ORYC_FILE_TYPES ORYC_ADD_EXTENSION
  !insertmacro ORYC_NOTIFY_ASSOCIATIONS
!macroend

!macro ORYC_UNREGISTER_OPEN_WITH
  ReadRegStr $0 HKCU "${ORYC_APPLICATION}\shell\open\command" ""
  ${If} $0 == '${ORYC_OPEN_COMMAND}'
    !insertmacro ORYC_FILE_TYPES ORYC_REMOVE_EXTENSION
    DeleteRegKey HKCU "${ORYC_CLASSES}\Oryc.Pdf"
    DeleteRegKey HKCU "${ORYC_CLASSES}\Oryc.Markdown"
    DeleteRegKey HKCU "${ORYC_CLASSES}\Oryc.Image"
    DeleteRegKey HKCU "${ORYC_APPLICATION}"
    !insertmacro ORYC_NOTIFY_ASSOCIATIONS
  ${EndIf}
!macroend

; fabula.vision installer hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).
;
; The finish page keeps Tauri's two questions: run the program, desktop shortcut. This app has nothing to do at login,
; so it does not offer to start with Windows.

!include LogicLib.nsh

; Audiobooks: an entry under "Open with", and one in the context menu of M4B files. The program that opens them on a
; double click stays what it was: `bundle.fileAssociations` would take its place, and a ProgID under OpenWithProgids
; becomes the default as soon as no other is set (tested on Windows 11).
!define FABULA_APP "Software\Classes\Applications\${MAINBINARYNAME}.exe"
!define FABULA_VERB "Software\Classes\SystemFileAssociations\.m4b\shell\${BUNDLEID}"

!macro FABULA_TELL_EXPLORER
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)' ; SHCNE_ASSOCCHANGED
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${FABULA_APP}" "FriendlyAppName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${FABULA_APP}\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr HKCU "${FABULA_APP}\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr HKCU "${FABULA_APP}\SupportedTypes" ".m4b" ""
  WriteRegStr HKCU "${FABULA_APP}\SupportedTypes" ".m4a" ""
  ${If} $LANGUAGE = 1031
    WriteRegStr HKCU "${FABULA_VERB}" "" "Mit ${PRODUCTNAME} bearbeiten"
  ${Else}
    WriteRegStr HKCU "${FABULA_VERB}" "" "Edit with ${PRODUCTNAME}"
  ${EndIf}
  WriteRegStr HKCU "${FABULA_VERB}" "Icon" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr HKCU "${FABULA_VERB}\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !insertmacro FABULA_TELL_EXPLORER
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; An update (/UPDATE) keeps the entries.
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${FABULA_APP}"
    DeleteRegKey HKCU "${FABULA_VERB}"
    ; Only what nobody else uses.
    DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\.m4b\shell"
    DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\.m4b"
    !insertmacro FABULA_TELL_EXPLORER
  ${EndIf}
!macroend
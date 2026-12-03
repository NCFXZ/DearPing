; Tauri's default uninstall template deletes this Run value after PREUNINSTALL.
; Save a foreign installation's value and restore it after that default cleanup.
; Leave the current installation's value to the template, which respects UpdateMode.
Var /GLOBAL DearPing_PreservedAutorun

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $DearPing_PreservedAutorun ""
  Push $R0
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DearPing"
  ${If} $R0 != ""
  ${AndIf} $R0 != '"$INSTDIR\DearPing.exe"'
    StrCpy $DearPing_PreservedAutorun $R0
  ${EndIf}
  Pop $R0
  ClearErrors
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DearPing_PreservedAutorun != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DearPing" $DearPing_PreservedAutorun
  ${EndIf}
!macroend

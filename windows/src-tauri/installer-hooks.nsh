; Preserve the artwork ratio when Windows changes the dialog units for DPI or language.
!define MUI_HEADERIMAGE_BITMAP_STRETCH AspectFitHeight
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH AspectFitHeight

; Tauri's default uninstall template deletes this Run value after PREUNINSTALL.
; Save a foreign installation's value and restore it after that default cleanup.
; Leave the current installation's value to the template, which respects UpdateMode.
Var /GLOBAL DearPing_PreservedAutorun

; Rename the shortcut Tauri created so it retains its icon, target and AppUserModelID.
; An unrelated shortcut at either path belongs to its owner and is left alone.
!macro DearPingRenameLink from to
  !insertmacro IsShortcutTarget "${from}" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $R1
  ${If} $R1 = 1
    ${If} ${FileExists} "${to}"
      !insertmacro IsShortcutTarget "${to}" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $R1
      ${If} $R1 = 1
        Delete "${from}"
      ${EndIf}
    ${Else}
      Rename "${from}" "${to}"
    ${EndIf}
  ${EndIf}
!macroend

!macro DearPingApplyDisplayLanguage
  Push $R0
  Push $R1
  System::Call 'kernel32::GetUserDefaultUILanguage() i.s'
  Pop $R0
  IntOp $R0 $R0 & 0x3ff
  ${If} $R0 = 0x04
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "心念"
    !insertmacro DearPingRenameLink "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$SMPROGRAMS\心念.lnk"
    !insertmacro DearPingRenameLink "$DESKTOP\${PRODUCTNAME}.lnk" "$DESKTOP\心念.lnk"
  ${Else}
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
    !insertmacro DearPingRenameLink "$SMPROGRAMS\心念.lnk" "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    !insertmacro DearPingRenameLink "$DESKTOP\心念.lnk" "$DESKTOP\${PRODUCTNAME}.lnk"
  ${EndIf}
  Pop $R1
  Pop $R0
  ClearErrors
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro DearPingApplyDisplayLanguage
!macroend

; The interactive Finish page creates the desktop shortcut after POSTINSTALL.
!macro NSIS_HOOK_PREFINISHPAGE
  ; NSIS uses ^Name for the localized wizard title and MUI page headings.
  LangString ^Name 2052 "心念"
  LangString ^Name 1028 "心念"
  Function DearPingCreateDesktopShortcut
    Call CreateOrUpdateDesktopShortcut
    !insertmacro DearPingApplyDisplayLanguage
  FunctionEnd
  !undef MUI_FINISHPAGE_SHOWREADME_FUNCTION
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION DearPingCreateDesktopShortcut
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $DearPing_PreservedAutorun ""
  Push $R0
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DearPing"
  ${If} $R0 != ""
  ${AndIf} $R0 != '"$INSTDIR\DearPing.exe"'
    StrCpy $DearPing_PreservedAutorun $R0
  ${EndIf}
  Pop $R0
  ; An in-place update keeps shortcuts for the replacement installer.
  ${If} $UpdateMode != 1
    Push $R1
    !insertmacro IsShortcutTarget "$SMPROGRAMS\心念.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $R1
    ${If} $R1 = 1
      Delete "$SMPROGRAMS\心念.lnk"
    ${EndIf}
    !insertmacro IsShortcutTarget "$DESKTOP\心念.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $R1
    ${If} $R1 = 1
      Delete "$DESKTOP\心念.lnk"
    ${EndIf}
    Pop $R1
  ${EndIf}
  ClearErrors
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DearPing_PreservedAutorun != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DearPing" $DearPing_PreservedAutorun
  ${EndIf}
!macroend

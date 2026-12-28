Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!define UninstallKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\com.logitropic.prism"

Name "Prism"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Prism"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Prism"
VIAddVersionKey "FileDescription" "Prism Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Prism contributors"
!define MUI_ICON "${ICONFILE}"
!define MUI_UNICON "${ICONFILE}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Prism requires 64-bit Windows."
    Abort
  ${EndIf}
FunctionEnd

Section "Prism"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${APP}\Prism.exe"
  File "${ICONFILE}"
  SetOutPath "$INSTDIR\resources"
  File /r "${APP}\resources\*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ; Prism verifies the staged app before swapping it into the installed folder.
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/PRISMSTAGE" $1
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  CreateShortcut "$SMPROGRAMS\Prism.lnk" "$INSTDIR\Prism.exe" "" "$INSTDIR\Prism.ico"
  WriteRegStr HKCU "${UninstallKey}" "DisplayName" "Prism"
  WriteRegStr HKCU "${UninstallKey}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UninstallKey}" "DisplayIcon" "$INSTDIR\Prism.ico"
  WriteRegStr HKCU "${UninstallKey}" "Publisher" "Logitropic"
  WriteRegStr HKCU "${UninstallKey}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UninstallKey}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UninstallKey}" "NoModify" 1
  WriteRegDWORD HKCU "${UninstallKey}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\Prism.lnk"
  DeleteRegKey HKCU "${UninstallKey}"
  Delete "$INSTDIR\Prism.exe"
  Delete "$INSTDIR\Prism.ico"
  Delete "$INSTDIR\Uninstall.exe"
  !include "${RESOURCE_CLEANUP}"
  RMDir "$INSTDIR"
SectionEnd

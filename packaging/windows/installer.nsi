; Installs for the current user only, which needs no administrator. Songs, library and settings are never touched.
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Adrenaline"
!define STARTUP "Software\Microsoft\Windows\CurrentVersion\Run"

Name "Adrenaline"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Adrenaline"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
BrandingText " "

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Adrenaline"
VIAddVersionKey CompanyName "Alixsep"
VIAddVersionKey FileDescription "Adrenaline Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "AGPL-3.0-only"

!define MUI_ICON "..\..\assets\adrenaline.ico"
!define MUI_UNICON "..\..\assets\adrenaline.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Adrenaline.exe"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
    SetOutPath "$INSTDIR"
    File "${FILES}/Adrenaline.exe"
    File "${FILES}/LICENSE"
    File "${FILES}/LICENSE-GPL"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Adrenaline.lnk" "$INSTDIR\Adrenaline.exe"

    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Adrenaline"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Adrenaline.exe"
    WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Alixsep"
    WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/alixsep/adrenaline"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

Section Uninstall
    Delete "$INSTDIR\Adrenaline.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\LICENSE-GPL"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\Adrenaline.lnk"
    DeleteRegValue HKCU "${STARTUP}" "Adrenaline"
    DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd

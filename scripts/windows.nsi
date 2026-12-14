Unicode true
!include "FileFunc.nsh"
!define PRODUCT "Qzyrium-clash Blazing"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\QzyriumBlazing"
Name "${PRODUCT} ${VERSION}"
OutFile "${OUTPUT}"
Icon "..\resources\icon.ico"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Var CheckBundle

!ifdef SETUP
  !include "MUI2.nsh"
  InstallDir "$LOCALAPPDATA\Programs\Qzyrium-clash-Blazing"
  InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
  !define MUI_ICON "..\resources\icon.ico"
  !insertmacro MUI_PAGE_DIRECTORY
  !insertmacro MUI_PAGE_INSTFILES
  !insertmacro MUI_UNPAGE_CONFIRM
  !insertmacro MUI_UNPAGE_INSTFILES
  !insertmacro MUI_LANGUAGE "English"
  !insertmacro MUI_LANGUAGE "Russian"
!else
  SilentInstall silent
  AutoCloseWindow true
!endif

Function .onInit
  ${GetParameters} $R0
  StrCpy $CheckBundle 0
  StrCmp $R0 "/CHECKBUNDLE" 0 +3
    SetSilent silent
    StrCpy $CheckBundle 1
FunctionEnd

Section
  !ifdef PORTABLE
    InitPluginsDir
    StrCpy $INSTDIR "$PLUGINSDIR\Blazing"
  !else
    StrCmp $CheckBundle 1 0 payload
      InitPluginsDir
      StrCpy $INSTDIR "$PLUGINSDIR\Blazing"
    payload:
  !endif
  SetOutPath "$INSTDIR"
  File /r "${PAYLOAD}\*"
  StrCmp $CheckBundle 1 0 normal
    ClearErrors
    ExecWait '"$INSTDIR\qzyrium-vpn.exe" --check-bundle' $0
    IfErrors failed
    SetErrorLevel $0
    Quit
  normal:
  !ifdef SETUP
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\qzyrium-vpn.exe"
    CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\qzyrium-vpn.exe"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\qzyrium-vpn.exe"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  !else
    ClearErrors
    ExecWait '"$INSTDIR\qzyrium-vpn.exe" $R0' $0
    IfErrors failed
    SetErrorLevel $0
  !endif
  Goto done
  failed:
    SetErrorLevel 1
  done:
SectionEnd

!ifdef SETUP
Section "Uninstall"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$INSTDIR\qzyrium-vpn.exe"
  Delete "$INSTDIR\resources\sidecar\mihomo.exe"
  Delete "$INSTDIR\resources\files\country.mmdb"
  Delete "$INSTDIR\resources\files\geoip.dat"
  Delete "$INSTDIR\resources\files\geosite.dat"
  Delete "$INSTDIR\licenses\GPL-3.0"
  Delete "$INSTDIR\licenses\Twemoji-NOTICE.txt"
  Delete "$INSTDIR\licenses\Twemoji-LICENSE-GRAPHICS"
  Delete "$INSTDIR\licenses\Country-Centers-NOTICE"
  Delete "$INSTDIR\licenses\ScienceGothic-OFL"
  Delete "$INSTDIR\licenses\globe-land.LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR\licenses"
  RMDir "$INSTDIR\resources\sidecar"
  RMDir "$INSTDIR\resources\files"
  RMDir "$INSTDIR\resources"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
!endif

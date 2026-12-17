Unicode true
!include "FileFunc.nsh"
!define PRODUCT "Qzyrium - Clash (Blaze)"
!define APP_EXE "${PRODUCT}.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\QzyriumBlazing"
Name "${PRODUCT} ${VERSION}"
OutFile "${OUTPUT}"
Icon "..\resources\icon.ico"
RequestExecutionLevel user
VIProductVersion "${FILEVERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT}"
!ifdef SETUP
  VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT} Setup"
!else
  VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT}"
!endif
VIAddVersionKey /LANG=1033 "InternalName" "${PRODUCT}"
VIAddVersionKey /LANG=1033 "CompanyName" "MISQZY"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (C) MISQZY"
SetCompressor /SOLID lzma
Var CheckBundle

!ifdef SETUP
  !include "MUI2.nsh"
  InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
  InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
  !define MUI_ICON "..\resources\icon.ico"
  !define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
  !insertmacro MUI_PAGE_DIRECTORY
  !insertmacro MUI_PAGE_INSTFILES
  !insertmacro MUI_PAGE_FINISH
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
  !ifdef SETUP
    StrCmp $CheckBundle 1 extract_payload
    ; Wait briefly for a graceful in-app shutdown during self-update so running binaries unlock cleanly.
    StrCpy $R1 0
    wait_unlock_loop:
      IfFileExists "$INSTDIR\${APP_EXE}" 0 check_legacy_lock
      ClearErrors
      FileOpen $1 "$INSTDIR\${APP_EXE}" a
      IfErrors wait_unlock_sleep
      FileClose $1
    check_legacy_lock:
      IfFileExists "$INSTDIR\qzyrium-vpn.exe" 0 extract_payload
      ClearErrors
      FileOpen $1 "$INSTDIR\qzyrium-vpn.exe" a
      IfErrors wait_unlock_sleep
      FileClose $1
      Goto extract_payload
    wait_unlock_sleep:
      IntOp $R1 $R1 + 1
      IntCmp $R1 16 extract_payload 0 extract_payload
      Sleep 500
      Goto wait_unlock_loop
    extract_payload:
  !endif
  File /r "${PAYLOAD}\*"
  StrCmp $CheckBundle 1 0 normal
    ClearErrors
    ExecWait '"$INSTDIR\${APP_EXE}" --check-bundle' $0
    IfErrors failed
    SetErrorLevel $0
    Quit
  normal:
  !ifdef SETUP
    Delete "$INSTDIR\qzyrium-vpn.exe"
    Delete "$DESKTOP\Qzyrium-clash Blazing.lnk"
    Delete "$SMPROGRAMS\Qzyrium-clash Blazing.lnk"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${APP_EXE}"
    CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${APP_EXE}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL}" "Publisher" "MISQZY"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  !else
    ClearErrors
    ExecWait '"$INSTDIR\${APP_EXE}" --portable $R0' $0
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
  Delete "$INSTDIR\${APP_EXE}"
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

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
SetCompressor lzma
Var CheckBundle
Var IsUpdate
Var RelaunchSilent

!ifdef SETUP
  !include "MUI2.nsh"
  InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
  InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
  !define MUI_ICON "..\resources\icon.ico"
  !define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipDirPageOnUpgrade
  !insertmacro MUI_PAGE_DIRECTORY
  !insertmacro MUI_PAGE_INSTFILES
  !insertmacro MUI_PAGE_FINISH
  !insertmacro MUI_UNPAGE_CONFIRM
  !insertmacro MUI_UNPAGE_INSTFILES
  !insertmacro MUI_LANGUAGE "English"
  !insertmacro MUI_LANGUAGE "Russian"
  LangString MSG_APP_RUNNING ${LANG_ENGLISH} "Qzyrium VPN is currently running. Please close it completely and retry installation."
  LangString MSG_APP_RUNNING ${LANG_RUSSIAN} "Qzyrium VPN сейчас запущен. Полностью закройте приложение и повторите установку."

  Function SkipDirPageOnUpgrade
    ; Skip folder selection when upgrading over an existing installation.
    IfFileExists "$INSTDIR\${APP_EXE}" 0 +2
      Abort
    IfFileExists "$INSTDIR\qzyrium-vpn.exe" 0 +2
      Abort
  FunctionEnd
!else
  SilentInstall silent
  AutoCloseWindow true
!endif

Function .onInit
  ${GetParameters} $R0
  StrCpy $CheckBundle 0
  StrCpy $IsUpdate 0
  StrCpy $RelaunchSilent 0
  StrCmp $R0 "/CHECKBUNDLE" 0 check_update_flag
    SetSilent silent
    StrCpy $CheckBundle 1
    Goto init_done
  check_update_flag:
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  IfErrors init_done
    SetSilent silent
    StrCpy $IsUpdate 1
    ClearErrors
    ${GetOptions} $R0 "/SILENTLAUNCH" $R1
    IfErrors init_done
      StrCpy $RelaunchSilent 1
  init_done:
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
    ; If the application is still open (e.g. manual upgrade over a running window/tray), close it cleanly
    ; instead of aborting with a lock conflict.
    StrCpy $R1 0
    StrCpy $R2 0
    wait_unlock_loop:
      IfFileExists "$INSTDIR\${APP_EXE}" 0 check_mihomo_lock
      ClearErrors
      FileOpen $1 "$INSTDIR\${APP_EXE}" a
      IfErrors handle_file_lock
      FileClose $1
    check_mihomo_lock:
      IfFileExists "$INSTDIR\resources\sidecar\mihomo.exe" 0 check_service_lock
      ClearErrors
      FileOpen $1 "$INSTDIR\resources\sidecar\mihomo.exe" a
      IfErrors handle_file_lock
      FileClose $1
    check_service_lock:
      IfFileExists "$INSTDIR\qzyrium-service.exe" 0 check_legacy_lock
      ClearErrors
      FileOpen $1 "$INSTDIR\qzyrium-service.exe" a
      IfErrors handle_file_lock
      FileClose $1
    check_legacy_lock:
      IfFileExists "$INSTDIR\qzyrium-vpn.exe" 0 extract_payload
      ClearErrors
      FileOpen $1 "$INSTDIR\qzyrium-vpn.exe" a
      IfErrors handle_file_lock
      FileClose $1
      Goto extract_payload
    handle_file_lock:
      IntOp $R1 $R1 + 1
      ; After 2 seconds of waiting for graceful exit, send polite WM_CLOSE first.
      IntCmp $R1 4 try_polite_close 0 try_polite_close
      Sleep 500
      Goto wait_unlock_loop
    try_polite_close:
      IntCmp $R2 0 0 try_force_close try_force_close
      StrCpy $R2 1
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /IM "${APP_EXE}"'
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /IM "qzyrium-vpn.exe"'
      Sleep 1000
      Goto wait_unlock_loop
    try_force_close:
      IntCmp $R2 1 0 check_lock_timeout check_lock_timeout
      IntCmp $R1 8 0 wait_before_force 0
      StrCpy $R2 2
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "${APP_EXE}"'
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "qzyrium-vpn.exe"'
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "mihomo.exe"'
      ClearErrors
      ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\QzyriumTunService" "ImagePath"
      StrCmp $0 "" skip_stop_service
        ExecShellWait "runas" "$SYSDIR\sc.exe" "stop QzyriumTunService"
      skip_stop_service:
      ClearErrors
      Sleep 1000
      Goto wait_unlock_loop
    wait_before_force:
      Sleep 500
      Goto wait_unlock_loop
    check_lock_timeout:
      IntCmp $R1 20 lock_abort 0 lock_abort
      Sleep 500
      Goto wait_unlock_loop
    lock_abort:
      MessageBox MB_OK|MB_ICONSTOP "$(MSG_APP_RUNNING)" /SD IDOK
      Abort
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
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" '"$INSTDIR\${APP_EXE}"'
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    StrCmp $IsUpdate 1 0 done
      StrCmp $RelaunchSilent 1 0 relaunch_normal
        Exec '"$INSTDIR\${APP_EXE}" --silent'
        Goto done
      relaunch_normal:
        Exec '"$INSTDIR\${APP_EXE}"'
  !else
    ClearErrors
    ExecWait '"$INSTDIR\${APP_EXE}" --portable --portable-exe "$EXEPATH" $R0' $0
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
  ; Stop running application & core cleanly before removing files
  nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "${APP_EXE}"'
  nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "qzyrium-vpn.exe"'
  nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "mihomo.exe"'
  Sleep 500
  ; Remove TUN helper service if installed
  ClearErrors
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\QzyriumTunService" "ImagePath"
  StrCmp $0 "" skip_uninstall_service
  IfFileExists "$INSTDIR\qzyrium-service.exe" 0 skip_uninstall_service
    ExecShellWait "runas" "$INSTDIR\qzyrium-service.exe" "--uninstall"
    Sleep 500
  skip_uninstall_service:
  ClearErrors
  ; Remove autostart Run entry, legacy scheduled tasks, and registered URI schemes
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT}"
  nsExec::ExecToStack '"$SYSDIR\schtasks.exe" /Delete /TN "${PRODUCT}" /F'
  nsExec::ExecToStack '"$SYSDIR\schtasks.exe" /Delete /TN "${PRODUCT} Elevate" /F'
  nsExec::ExecToStack '"$SYSDIR\schtasks.exe" /Delete /TN "Qzyrium-clash-blazing-elevate" /F'
  DeleteRegKey HKCU "Software\Classes\clash"
  DeleteRegKey HKCU "Software\Classes\clash-meta"
  DeleteRegKey HKCU "Software\Classes\clashmeta"
  DeleteRegKey HKCU "Software\Classes\qzyrium"
  DeleteRegKey HKCU "Software\Classes\mihomo"
  DeleteRegKey HKCU "Software\Classes\Applications\${APP_EXE}"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\qzyrium-service.exe"
  Delete "$INSTDIR\qzyrium-vpn.exe"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\resources"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
!endif

Unicode true
!include "MUI2.nsh"

Name "CrabSpace ${APP_VERSION}"
OutFile "..\..\dist\CrabSpace-${APP_VERSION}-windows-x86_64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\CrabSpace"
RequestExecutionLevel user
SetCompressor /SOLID lzma

BrandingText "CrabSpace   ·   ${APP_VERSION}"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\CrabSpace"
!define CTX_DIR "Software\Classes\Directory\shell\CrabSpace"
!define CTX_BG "Software\Classes\Directory\Background\shell\CrabSpace"
!define MUI_ICON "..\..\dist\crabspace.ico"
!define MUI_UNICON "..\..\dist\crabspace.ico"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "CrabSpace ${APP_VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Native, local-first storage intelligence for Windows.$\r$\n$\r$\nInstalls cleanly for your user account (no administrator privileges required). Your existing SQLite history and preferences are always preserved during upgrades."
!insertmacro MUI_PAGE_WELCOME

!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose the installation folder. Keep the same folder when updating an existing installation."
!insertmacro MUI_PAGE_DIRECTORY

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_TITLE "CrabSpace is ready"
!define MUI_FINISHPAGE_TEXT "Launch CrabSpace from the Start Menu, press Ctrl+K for Quick Jump, or right-click any folder in Explorer to analyze it."
!define MUI_FINISHPAGE_RUN "$INSTDIR\crabspace.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch CrabSpace"
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "CrabSpace will be removed from your computer. Your local SQLite history and config.toml will be preserved."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SpanishInternational"

Function .onInit
  IfSilent done
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  StrCmp $0 "" done
  IfFileExists "$0\crabspace.exe" 0 done
  StrCpy $INSTDIR "$0"
  done:
FunctionEnd

Section "CrabSpace (Required)" SecCore
  SectionIn RO
  SetShellVarContext current
  SetOutPath "$INSTDIR"

  File "${APP_BIN}"
  File "..\..\README.md"
  File "..\..\LICENSE"
  File "..\..\assets\fonts\*.txt"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  IfSilent done
  WriteRegStr HKCU "${ARP}" "DisplayName" "CrabSpace"
  WriteRegStr HKCU "${ARP}" "Publisher" "M. H. Alberto"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\crabspace.exe"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${ARP}" "URLInfoAbout" "https://mhalberto.github.io/crabdisk/"
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1

  CreateShortcut "$SMPROGRAMS\CrabSpace.lnk" "$INSTDIR\crabspace.exe"
  done:
SectionEnd

Section "Desktop Shortcut" SecDesktop
  SetShellVarContext current
  IfSilent done
  CreateShortcut "$DESKTOP\CrabSpace.lnk" "$INSTDIR\crabspace.exe"
  WriteRegDWORD HKCU "${ARP}" "DesktopLink" 1
  done:
SectionEnd

Section "Explorer Context Menu (Analyze with CrabSpace)" SecContextMenu
  IfSilent done
  WriteRegStr HKCU "${CTX_DIR}" "" "Analyze with CrabSpace"
  WriteRegStr HKCU "${CTX_DIR}" "Icon" '"$INSTDIR\crabspace.exe",0'
  WriteRegStr HKCU "${CTX_DIR}\command" "" '"$INSTDIR\crabspace.exe" "%1"'

  WriteRegStr HKCU "${CTX_BG}" "" "Analyze folder with CrabSpace"
  WriteRegStr HKCU "${CTX_BG}" "Icon" '"$INSTDIR\crabspace.exe",0'
  WriteRegStr HKCU "${CTX_BG}\command" "" '"$INSTDIR\crabspace.exe" "%V"'
  done:
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} "Core CrabSpace native application, Start Menu entry, and uninstaller."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Adds a CrabSpace shortcut to your Desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecContextMenu} "Adds 'Analyze with CrabSpace' when right-clicking any folder in Windows Explorer."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetShellVarContext current
  DeleteRegKey HKCU "${CTX_DIR}"
  DeleteRegKey HKCU "${CTX_BG}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "CrabSpace"

  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 leaveLinks
  Delete "$DESKTOP\CrabSpace.lnk"
  Delete "$SMPROGRAMS\CrabSpace.lnk"
  DeleteRegKey HKCU "${ARP}"
  leaveLinks:

  Delete "$INSTDIR\crabspace.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Inter-OFL.txt"
  Delete "$INSTDIR\ibmplexmono-OFL.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd

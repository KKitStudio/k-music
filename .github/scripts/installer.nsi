; ============================================================================
;  Kmusic installer (NSIS, Unicode)
;
;  Build (run from repo root):
;    makensis /NOCD /DPRODUCT_VERSION=0.12.6 /DDIST_DIR=dist .github/scripts/installer.nsi
;  Output:
;    kmusic-setup-<version>-x64.exe   (in repo root)
;
;  Design notes (learned from project facts - do not remove):
;    1) ASCII-only comments/UI text. The app writes runtime config
;       (kqk-app.toml, library.db, .guest, kqk-instance.port,
;       kqk-window.state, app.log) into its OWN exe directory, so we install
;       per-user under $LOCALAPPDATA\Programs\Kmusic (no UAC, writable).
;    2) Runtime config files are EXCLUDED from the file copy so a reinstall /
;       upgrade never overwrites the user's existing data.
;    3) WebView2 runtime is detected via the official EdgeUpdate client GUID;
;       if missing, the Evergreen bootstrapper is downloaded (system TLS via
;       PowerShell, follows fwlink redirect) and run silently. Failure is
;       non-fatal - the app itself also prompts at first launch.
;    4) Uninstallation gives the user explicit choices: core program files are
;       required, while user settings/guest data and the plugin folder are
;       optional and unchecked by default. Removal is whitelist-based and is
;       skipped if a music library (.mt or audio files) is found under
;       $INSTDIR, so user music is never deleted.
; ============================================================================

!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "0.0.0"
!endif

!define PRODUCT_NAME "Kmusic"
!define PUBLISHER "KKitStudio"
!define WEBVIEW2_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define WEBVIEW2_BOOTSTRAPPER "https://go.microsoft.com/fwlink/p/?LinkId=2124703"

!include "MUI2.nsh"

Name "${PRODUCT_NAME}"
OutFile "kmusic-setup-${PRODUCT_VERSION}-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Kmusic"
InstallDirRegKey HKCU "Software\KKitStudio\Kmusic" "InstallDir"
RequestExecutionLevel user

VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION}.0"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME} Installer"
VIAddVersionKey "LegalCopyright" "Copyright (C) 2026 ${PUBLISHER}"

!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!ifndef DIST_DIR
  !define DIST_DIR "dist"
!endif

Section "Install" SecInstall
  SetOutPath "$INSTDIR"

  ; Install everything EXCEPT runtime-generated user config (preserve on upgrade).
  SetOverwrite on
  ; mt-cli.exe is no longer shipped; exclude defensively even if a stale copy exists.
  File /r /x "kqk-app.toml" /x "library.db" /x ".guest" /x "kqk-instance.port" /x "kqk-window.state" /x "app.log" /x "mt-cli.exe" "${DIST_DIR}\*"

  ; Start menu + desktop shortcuts.
  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\kmusic.exe"
  CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\kmusic.exe"

  ; Uninstaller + registry entries (per-user, HKCU - no admin needed).
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "UninstallString" "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "Publisher" "${PUBLISHER}"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}" "NoRepair" 1

  ; Remember install dir for the directory page on reinstall.
  WriteRegStr HKCU "Software\KKitStudio\Kmusic" "InstallDir" "$INSTDIR"

  ; Best-effort: ensure WebView2 runtime (silent, non-fatal).
  Call EnsureWebView2
SectionEnd

Function EnsureWebView2
  ClearErrors
  ReadRegStr $0 HKLM "Software\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_GUID}" "pv"
  IfErrors 0 WebView2Done
  ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_GUID}" "pv"
  IfErrors 0 WebView2Done

  ; Missing: download Evergreen bootstrapper (PowerShell follows the fwlink
  ; redirect and uses system TLS) then run it silently.
  StrCpy $1 "$TEMP\MicrosoftEdgeWebview2Setup.exe"
  StrCpy $2 "powershell -NoProfile -WindowStyle Hidden -Command $\"Invoke-WebRequest -Uri $\"${WEBVIEW2_BOOTSTRAPPER}$\" -OutFile $\"$1$\" -UseBasicParsing$\""
  ExecWait $2
  IfFileExists $1 0 WebView2Done
  ExecWait '"$1" /silent /install'
  Delete $1
WebView2Done:
FunctionEnd

; Uninstaller details are visible so the guard's skip messages can be read.
ShowUninstDetails show

; Recursively scans $R0 for a .mt directory or a common audio file.
; Sets $8 to "1" on the first match. Uses $R0..$R3 and the stack.
; NSIS has no StrCmpI: StrCmp is already case-insensitive (use LogicLib S== for case-sensitive).
Function un.CheckLibraryInDir
  FindFirst $R1 $R2 "$R0\*.*"
  IfErrors 0 CheckEntry
  Return

CheckEntry:
  StrCmp $R2 "." CheckNext
  StrCmp $R2 ".." CheckNext
  IfFileExists "$R0\$R2\*.*" 0 CheckAudioFile

  ; A .mt directory means a music library lives inside $INSTDIR.
  StrCmp $R2 ".mt" LibraryFound

  ; Recurse into other subdirectories, saving this level's path and handle.
  Push $R0
  Push $R1
  StrCpy $R0 "$R0\$R2"
  Call un.CheckLibraryInDir
  Pop $R1
  Pop $R0
  StrCmp $8 "1" LibraryFound
  Goto CheckNext

CheckAudioFile:
  StrCpy $R3 "$R2" 4 -4
  StrCmp $R3 ".mp3" LibraryFound
  StrCmp $R3 ".wav" LibraryFound
  StrCmp $R3 ".m4a" LibraryFound
  StrCmp $R3 ".ogg" LibraryFound
  StrCmp $R3 ".aac" LibraryFound
  StrCpy $R3 "$R2" 5 -5
  StrCmp $R3 ".flac" LibraryFound
  StrCmp $R3 ".opus" LibraryFound

CheckNext:
  FindNext $R1 $R2
  IfErrors CheckDone
  Goto CheckEntry

LibraryFound:
  StrCpy $8 "1"
CheckDone:
  FindClose $R1
FunctionEnd

Function un.onInit
  StrCpy $8 ""
  StrCpy $R0 "$INSTDIR"
  Call un.CheckLibraryInDir
FunctionEnd

; 1) Core program files: always selected and read-only.
Section "un.Core program files" SecUnCore
  SectionIn RO

  StrCmp $8 "1" CoreLibraryProtected

  ; Shortcuts created by the installer.
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"

  ; Program whitelist (see tools/package_gui.bat) plus historical leftovers.
  Delete "$INSTDIR\kmusic.exe"
  Delete "$INSTDIR\mt-gui.exe"
  Delete "$INSTDIR\k_music.exe"
  Delete "$INSTDIR\mt-cli.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\plugin\README.md"
  RMDir "$INSTDIR\plugin"
  RMDir /r "$INSTDIR\frontend"
  Delete "$INSTDIR\uninstall.exe"

  ; Remove $INSTDIR only if empty; retained user data keeps the folder.
  RMDir "$INSTDIR"
  Goto CoreRegistryCleanup

CoreLibraryProtected:
  DetailPrint "Library data (.mt or audio files) found under $INSTDIR."
  DetailPrint "Skipped file removal to protect your music library."
  MessageBox MB_ICONEXCLAMATION|MB_OK "A music library or audio files were found in $INSTDIR.$\r$\n$\r$\nFile removal was skipped so your music is not deleted. Move the library first and run this uninstaller again." /SD IDOK
  ; uninstall.exe is kept so the user can retry after moving the library.

CoreRegistryCleanup:
  ; Always clean HKCU uninstall keys to avoid a stale uninstall entry.
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"
  DeleteRegKey HKCU "Software\KKitStudio\Kmusic"
SectionEnd

; 2) App-level runtime data in the install folder: optional, off by default.
Section /o "un.User settings and guest data" SecUnUserData
  StrCmp $8 "1" UserDataProtected

  Delete "$INSTDIR\kqk-app.toml"
  Delete "$INSTDIR\library.db"
  Delete "$INSTDIR\kqk-instance.port"
  Delete "$INSTDIR\kqk-window.state"
  Delete "$INSTDIR\app.log"
  RMDir /r "$INSTDIR\.guest"
  Goto UserDataDone

UserDataProtected:
  DetailPrint "Skipped user data removal: library data found under $INSTDIR."
UserDataDone:
SectionEnd

; 3) Plugin directory (including user-added plugins): optional, off by default.
Section /o "un.Installed plugins" SecUnPlugins
  StrCmp $8 "1" PluginsProtected

  RMDir /r "$INSTDIR\plugin"
  Goto PluginsDone

PluginsProtected:
  DetailPrint "Skipped plugin removal: library data found under $INSTDIR."
PluginsDone:
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecUnCore} "Required: removes Kmusic program files, shortcuts and uninstall registry entries. Your music library and its .mt folder are never touched."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecUnUserData} "Optional (off by default): removes kqk-app.toml, .guest\, kqk-window.state, kqk-instance.port, app.log and library.db from the install folder."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecUnPlugins} "Optional (off by default): removes the plugin folder under the install directory, including plugins you added yourself."
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END

@echo off
REM ============================================================================
REM  Kmusic (musicMT) one-click packaging script  (dist builder)
REM
REM  Usage: double-click this file, or run  tools\package_gui.bat
REM
REM  WHAT IT DOES
REM    [1/4] cargo build --release -p mt-gui -p mt-cli (CLI kept as internal test harness, not shipped)
REM    [1.5/4] prune stale cargo target artifacts older than 30 days (cargo sweep)
REM    [2/4] copy target\release\mt-gui.exe -> dist\kmusic.exe (GUI entry) + README + LICENSE
REM    [3/4] mirror app\gui\frontend -> dist\frontend via robocopy /MIR (incremental-build fallback)
REM          create dist\plugin (empty + README); user-placed plugin tools are preserved
REM    [4/4] create a clean dist\kmusic-v<version>-windows-x64.zip matching the
REM          GitHub Release zip (whitelist staging in %TEMP%; skipped in CI),
REM          then archive all older kmusic-v*.zip into dist\history (keep only
REM          the current version zip in dist root).
REM
REM  The frontend static assets are normally copied by app/gui/build.rs at compile
REM    time, but build.rs only re-runs when frontend SOURCES change (rerun-if-changed).
REM    On an incremental build after dist was wiped, build.rs is skipped and
REM    dist\frontend is NOT restored. This script therefore ALSO syncs frontend
REM    explicitly via robocopy as an idempotent fallback. /MIR mirrors the source
REM    tree (recursive copy + purge of stale files), so files removed from the
REM    frontend source (e.g. classic.css in v0.15.0) do not linger in dist\frontend
REM    and get shipped in the release zip / installer. Only dist\frontend is
REM    mirrored; runtime config under dist\ (kqk-app.toml, .guest\, library.db,
REM    app.log) and dist\plugin\ are never touched.
REM
REM  *** RUNTIME CONFIG FILES ARE NEVER DELETED OR OVERWRITTEN ***
REM    Everything under dist\ that is produced at runtime is preserved:
REM    dist\kqk-app.toml, dist\.guest\, dist\library.db, dist\app.log ...
REM    These hold the user's test config (current library path, NCM tool path,
REM    import source, UI preferences). dist\plugin\ (user-placed tool binaries)
REM    is also preserved. They MUST survive every rebuild so the user does not
REM    have to re-select the library or reinstall plugins each time.
REM    This script overwrites kmusic.exe / README.md, and removes
REM    the obsolete dist\mt-gui.exe left by older builds. Runtime config stays.
REM
REM  *** WRITING RULES FOR THIS FILE (learned the hard way - do not remove) ***
REM    1) CRLF line endings. With LF-only, cmd.exe mis-parses the file and
REM       splits lines into bogus commands ("xxx is not recognized ...").
REM    2) ASCII only. Never put non-ASCII text in a .bat file. This machine's
REM       console code page is 936 (GBK) but a GBK-encoded .bat breaks under
REM       code page 65001, and a UTF-8 .bat breaks under 936 - cmd.exe
REM       mis-decodes multi-byte chars and loses byte alignment, which
REM       corrupts the parse. ASCII is the only encoding safe everywhere.
REM       All Chinese documentation lives in tools\dist_readme.md (UTF-8),
REM       which is copied to dist\README.md.
REM    3) No backticks - the backtick is cmd.exe's escape character.
REM    4) Do not switch code pages (chcp) inside the script - cmd re-reads the
REM       file with the new code page and the byte offset goes out of sync.
REM    5) Never compress dist\* directly for the local zip: dist doubles as the
REM       runtime folder (kqk-app.toml, .guest\, kqk-window.state, user plugins
REM       such as ncmdump.exe, and old zips). Copy only the 5 release items into
REM       a fresh %TEMP% staging dir so the zip matches GitHub Release exactly.
REM ============================================================================
setlocal
cd /d "%~dp0.."

echo [1/4] Building release (mt-gui + mt-cli, CLI internal only) ...
cargo build --release -p mt-gui -p mt-cli
if errorlevel 1 (
  echo [ERR] Build failed. Make sure the Rust toolchain 'cargo' is installed
  echo       and that you are running this script from the project root.
  exit /b 1
)

echo [1.5/4] Pruning stale cargo target artifacts (older than 30 days) ...
where cargo-sweep >nul 2>&1
if errorlevel 1 (
  echo [WARN] cargo-sweep not installed, skip target cleanup. Install: cargo install cargo-sweep --locked
) else (
  cargo sweep --time 30
  if errorlevel 1 echo [WARN] cargo sweep failed, packaging continues.
)

echo [2/4] Copying exe / README into dist\ ...
if not exist dist mkdir dist
copy /Y target\release\mt-gui.exe dist\kmusic.exe >nul
if errorlevel 1 (
  echo [ERR] Cannot update dist\kmusic.exe - close Kmusic and retry.
  exit /b 1
)
if exist dist\mt-gui.exe del /f /q dist\mt-gui.exe >nul 2>&1
if exist dist\k_music.exe del /f /q dist\k_music.exe >nul 2>&1
if exist dist\mt-cli.exe del /f /q dist\mt-cli.exe >nul 2>&1
if exist tools\dist_readme.md copy /Y tools\dist_readme.md dist\README.md >nul
if exist LICENSE copy /Y LICENSE dist\LICENSE >nul

echo [3/4] Mirroring frontend into dist\frontend (robocopy /MIR; fallback when incremental build skips build.rs) ...
if not exist dist\frontend mkdir dist\frontend
robocopy app\gui\frontend dist\frontend /MIR
set ROBO_RC=%errorlevel%
if %ROBO_RC% GEQ 8 (
  echo [ERR] Frontend sync failed, robocopy exit code %ROBO_RC%
  exit /b 1
)
if %ROBO_RC% EQU 0 (
  echo [INFO] Frontend already in sync - 0 files copied, robocopy rc=0
) else (
  echo [INFO] Frontend mirrored - files copied, robocopy rc=%ROBO_RC%
)

echo [3/4] Preparing dist\plugin (empty dir + README; user tools are never removed) ...
if not exist dist\plugin mkdir dist\plugin
if exist app\plugin\README.md copy /Y app\plugin\README.md dist\plugin\README.md >nul

echo [4/4] Creating clean local release zip (skipped in CI) ...
if defined GITHUB_ACTIONS (
  echo [INFO] CI build - skip local zip - release.yml creates it at repo root.
  goto :zip_done
)
set "ZIP_VER="
for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " Cargo.toml') do set "ZIP_VER=%%v"
set "ZIP_VER=%ZIP_VER:"=%"
if not defined ZIP_VER (
  echo [WARN] Cannot read version from Cargo.toml, skip local zip.
  goto :zip_done
)
set "ZIP_STAGE=%TEMP%\kmusic-zip-stage-%RANDOM%"
if exist "%ZIP_STAGE%" rmdir /s /q "%ZIP_STAGE%"
mkdir "%ZIP_STAGE%\plugin"
copy /Y dist\kmusic.exe "%ZIP_STAGE%\kmusic.exe" >nul
if errorlevel 1 goto :zip_fail
copy /Y dist\README.md "%ZIP_STAGE%\README.md" >nul
if errorlevel 1 goto :zip_fail
copy /Y dist\LICENSE "%ZIP_STAGE%\LICENSE" >nul
if errorlevel 1 goto :zip_fail
copy /Y dist\plugin\README.md "%ZIP_STAGE%\plugin\README.md" >nul
if errorlevel 1 goto :zip_fail
robocopy dist\frontend "%ZIP_STAGE%\frontend" /MIR >nul
if errorlevel 8 goto :zip_fail
powershell -NoProfile -Command "Compress-Archive -Path '%ZIP_STAGE%\*' -DestinationPath 'dist\kmusic-v%ZIP_VER%-windows-x64.zip' -Force"
if errorlevel 1 goto :zip_fail
echo [INFO] Clean zip created: dist\kmusic-v%ZIP_VER%-windows-x64.zip

echo [4/4] Archiving older version zips into dist\history ...
if not exist dist\history mkdir dist\history
for /f "delims=" %%f in ('dir /b dist\kmusic-v*.zip 2^>nul') do (
    if /i not "%%f"=="kmusic-v%ZIP_VER%-windows-x64.zip" move "dist\%%f" "dist\history\%%f" >nul
)
goto :zip_cleanup

:zip_fail
echo [WARN] Local zip creation failed - packaging still succeeded.

:zip_cleanup
if exist "%ZIP_STAGE%" rmdir /s /q "%ZIP_STAGE%"

:zip_done
echo Done.
echo.
echo  Publish folder: dist\
echo     kmusic.exe   GUI entry - double-click it, no CLI needed
echo     frontend\     Frontend assets - synced explicitly by this script via robocopy
echo     README.md    Full Chinese documentation
echo.
echo  Preserved runtime config (never deleted or overwritten by this build):
if exist dist\kqk-app.toml echo     dist\kqk-app.toml
if exist dist\.guest echo     dist\.guest\
if exist dist\library.db echo     dist\library.db
goto :eof

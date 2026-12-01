@echo off
REM ============================================================================
REM  K music (musicMT) one-click packaging script  (dist builder)
REM
REM  Usage: double-click this file, or run  tools\package_gui.bat
REM
REM  WHAT IT DOES
REM    [1/3] cargo build --release -p mt-gui -p mt-cli
REM    [1.5/3] prune stale cargo target artifacts older than 30 days (cargo sweep)
REM    [2/3] copy target\release\mt-gui.exe -> dist\k_music.exe (GUI entry)
REM          copy target\release\mt-cli.exe -> dist\ + README
REM    [3/3] mirror app\gui\frontend -> dist\frontend via robocopy /MIR (incremental-build fallback)
REM          create dist\plugin (empty + README); user-placed plugin tools are preserved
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
REM    This script overwrites k_music.exe / mt-cli.exe / README.md, and removes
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
REM ============================================================================
setlocal
cd /d "%~dp0.."

echo [1/3] Building release (mt-gui + mt-cli) ...
cargo build --release -p mt-gui -p mt-cli
if errorlevel 1 (
  echo [ERR] Build failed. Make sure the Rust toolchain 'cargo' is installed
  echo       and that you are running this script from the project root.
  exit /b 1
)

echo [1.5/3] Pruning stale cargo target artifacts (older than 30 days) ...
where cargo-sweep >nul 2>&1
if errorlevel 1 (
  echo [WARN] cargo-sweep not installed, skip target cleanup. Install: cargo install cargo-sweep --locked
) else (
  cargo sweep --time 30
  if errorlevel 1 echo [WARN] cargo sweep failed, packaging continues.
)

echo [2/3] Copying exe / README into dist\ ...
if not exist dist mkdir dist
copy /Y target\release\mt-gui.exe dist\k_music.exe >nul
if errorlevel 1 (
  echo [ERR] Cannot update dist\k_music.exe - close K music and retry.
  exit /b 1
)
copy /Y target\release\mt-cli.exe dist\ >nul
if errorlevel 1 (
  echo [ERR] Cannot update dist\mt-cli.exe - close K music and retry.
  exit /b 1
)
if exist dist\mt-gui.exe del /f /q dist\mt-gui.exe >nul 2>&1
if exist tools\dist_readme.md copy /Y tools\dist_readme.md dist\README.md >nul

echo [3/3] Mirroring frontend into dist\frontend (robocopy /MIR; fallback when incremental build skips build.rs) ...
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

echo [3/3] Preparing dist\plugin (empty dir + README; user tools are never removed) ...
if not exist dist\plugin mkdir dist\plugin
if exist app\plugin\README.md copy /Y app\plugin\README.md dist\plugin\README.md >nul

echo Done.
echo.
echo  Publish folder: dist\
echo     k_music.exe   GUI entry - double-click it, no CLI needed
echo     mt-cli.exe    CLI tool (scan / import / serve / import-netease / ncm-organize)
echo     frontend\     Frontend assets - synced explicitly by this script via robocopy
echo     README.md    Full Chinese documentation
echo.
echo  Preserved runtime config (never deleted or overwritten by this build):
if exist dist\kqk-app.toml echo     dist\kqk-app.toml
if exist dist\.guest echo     dist\.guest\
if exist dist\library.db echo     dist\library.db
goto :eof

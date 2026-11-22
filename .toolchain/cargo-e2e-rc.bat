@echo off
REM Full test run with E2E server env + pinned RC resource compiler.
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>&1
set "TMP=E:\merak002\.toolchain\tmp-junction"
set "TEMP=E:\merak002\.toolchain\tmp-junction"
set "TMPDIR=E:\merak002\.toolchain\tmp-junction"
REM E1S5: out-of-repo temp root for is_repo guard tests (CI overrides TEST_TMPDIR itself).
if not defined TEST_TMPDIR set "TEST_TMPDIR=%LOCALAPPDATA%\Temp\merak-test-tmp"
if not exist "%TEST_TMPDIR%" mkdir "%TEST_TMPDIR%"
set "RC=C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe"
set "RC_x86_64_pc_windows_msvc=%RC%"
set "MERAK_E2E_NODE=C:\Program Files\nodejs\node.exe"
set "MERAK_E2E_FILESYSTEM_ENTRY=E:\merak002\.toolchain\mcp-servers\node_modules\@modelcontextprotocol\server-filesystem\dist\index.js"
set "MERAK_E2E_EVERYTHING_ENTRY=E:\merak002\.toolchain\mcp-servers\node_modules\@modelcontextprotocol\server-everything\dist\index.js"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cargo %*

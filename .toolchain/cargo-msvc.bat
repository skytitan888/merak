@echo off
REM Merak MSVC cargo wrapper (E5S4 toolchain fix).
REM Root cause of D8050 / link.exe 1104 in this sandbox: native cl/link cannot write
REM response/debug-record files under the inherited DSH sandbox TMP. Override TMP/TEMP to
REM the in-workspace physical temp dir, then load the MSVC environment and forward args.
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>&1
set "TMP=E:\merak002\.toolchain\tmp-junction"
set "TEMP=E:\merak002\.toolchain\tmp-junction"
set "TMPDIR=E:\merak002\.toolchain\tmp-junction"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cargo %*

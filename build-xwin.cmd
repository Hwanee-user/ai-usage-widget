@echo off
setlocal
cd /d "%~dp0"
set "X=%LOCALAPPDATA%\cargo-xwin\xwin"
set "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld"
set "RUSTFLAGS=-Lnative=%X%\crt\lib\x86_64 -Lnative=%X%\sdk\lib\um\x86_64 -Lnative=%X%\sdk\lib\ucrt\x86_64"
set "CARGO_HOME=%~dp0.cargo-home"
"%USERPROFILE%\.cargo\bin\cargo.exe" build --release --offline %*
exit /b %errorlevel%

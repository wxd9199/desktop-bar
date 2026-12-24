@echo off
setlocal
set "PATH=%LOCALAPPDATA%\Temp\mingw-msvcrt\mingw64\bin;%USERPROFILE%\.cargo\bin;%PATH%"
set "RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=. --remap-path-prefix=%CD%=."
cargo +nightly-x86_64-pc-windows-gnu build -Z build-std --release --target x86_64-win7-windows-gnu
if errorlevel 1 exit /b 1
copy /Y "target\x86_64-win7-windows-gnu\release\desktop-bar.exe" "desktop-bar.exe" >nul
echo built desktop-bar.exe

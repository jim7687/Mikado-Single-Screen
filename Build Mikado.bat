@echo off
rem Mikado: builds Shin Megami Tensei IV for PC from YOUR OWN decrypted copy of the game, from the command line.
rem Players don't need this: SMTIV_PC.exe installs everything and builds the game from its Install tab.
rem Instructions on how to obtain or decrypt the game are NOT provided.
setlocal EnableExtensions
cd /d "%~dp0"
title Mikado - build
echo.
echo  Mikado build
echo  ============
echo.
echo  NO GAME FILES ARE INCLUDED. Use only your own legally obtained, decrypted copy
echo  (Shin Megami Tensei IV USA .3ds. Its DLC .cia can go in the same folder. Leave the v1.2.0
echo  update out of it: the single screen uses the game without it).
echo  Never publish or share the game, keys, extracted files, generated code, saves or game assets.
echo  Fan project, not affiliated with Atlus, SEGA or Nintendo.
echo.

set "PATH=%USERPROFILE%\.cargo\bin;C:\msys64\ucrt64\bin;%PATH%"
where cargo >nul 2>nul || (echo  Rust is needed: https://rustup.rs ^(toolchain stable-x86_64-pc-windows-gnu^) & goto :fail)
where gcc >nul 2>nul || (echo  MinGW-w64 GCC is needed ^(MSYS2: pacman -S mingw-w64-ucrt-x86_64-gcc^) & goto :fail)
where git >nul 2>nul || (echo  git is needed: https://git-scm.com & goto :fail)

set "ROM="
if exist rom_path.txt set /p ROM=<rom_path.txt
if defined ROM if exist "%ROM%" (
    echo  ROM: %ROM%
    choice /m "  Use it"
    if not errorlevel 2 goto :build
)
for /f "usebackq delims=" %%R in (`powershell -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = 'Shin Megami Tensei IV (USA), decrypted .3ds / .cci'; $d.Filter = '3DS ROM (*.3ds;*.cci)|*.3ds;*.cci'; if ($d.ShowDialog() -eq 'OK') { $d.FileName }"`) do set "ROM=%%R"
if not defined ROM goto :fail
> rom_path.txt echo %ROM%

:build
echo.
echo  Building (20+ minutes the first time; log: build\build_game.log)
if not exist build mkdir build
cargo build-game "%ROM%" > build\build_game.log 2>&1
if errorlevel 1 (
    type build\build_game.log | more
    echo.
    echo  The build failed: see build\build_game.log.
    goto :fail
)
echo  Building the launcher...
pushd launcher
cargo build --release >> ..\build\build_game.log 2>&1
popd
if not exist launcher\target\release\SMTIV_PC.exe (
    echo  The launcher build failed: see build\build_game.log.
    goto :fail
)
rem [MIKADO] T153: the launcher and installer, at the top of the port's folder
copy /y launcher\target\release\SMTIV_PC.exe SMTIV_PC.exe >nul
rem [MIKADO] T130: the tool that fits translations to the port
echo  Building the translation tool...
cargo build --release --manifest-path tools\translate\Cargo.toml >> build\build_game.log 2>&1
if not exist tools\translate\target\release\smt4-translate.exe (
    echo  The translation tool build failed: see build\build_game.log. The game still runs, without translations.
)
if not exist translations mkdir translations
echo  Done. Open SMTIV_PC.exe: the launcher has the installer, every setting and the PLAY button.
pause
endlocal
exit /b 0

:fail
echo.
pause
endlocal
exit /b 1

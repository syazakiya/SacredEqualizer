@echo off
setlocal
cd /d "%~dp0"
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto missing
for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.Component.MSBuild -property installationPath`) do set "BUILD=%%i\MSBuild\Current\Bin\MSBuild.exe"
if not exist "%BUILD%" goto missing
if not exist bin mkdir bin
if not exist bin\EqualizerAPO-x64-1.4.2.exe (
  curl.exe --proto "=https" -fL https://downloads.sourceforge.net/project/equalizerapo/1.4.2/EqualizerAPO-x64-1.4.2.exe -o bin\EqualizerAPO-x64-1.4.2.exe || exit /b 1
)
powershell.exe -NoProfile -Command "if ((Get-FileHash 'bin\EqualizerAPO-x64-1.4.2.exe').Hash -ne '7403BE7427BBE1936A40DDED082829B6E217FC4F5990FEE5CBA501F0AE055AFA') {throw 'Equalizer APO checksum mismatch'}" || exit /b 1
if /i "%~1"=="test" (
  "%BUILD%" SacredEqualizer.csproj /t:Rebuild /p:Tests=true /nologo /verbosity:minimal || exit /b 1
  bin\Tests\Tests.exe || exit /b 1
)
"%BUILD%" SacredEqualizer.csproj /t:Rebuild /nologo /verbosity:minimal || exit /b 1
exit /b 0
:missing
echo Install Visual Studio Build Tools with .NET desktop development and .NET Framework 4.8 targeting pack.
exit /b 1

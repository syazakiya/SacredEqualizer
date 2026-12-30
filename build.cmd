@echo off
setlocal
cd /d "%~dp0"
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto missing
for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.Component.MSBuild -property installationPath`) do set "BUILD=%%i\MSBuild\Current\Bin\MSBuild.exe"
if not exist "%BUILD%" goto missing
if /i "%~1"=="test" (
  "%BUILD%" SacredEqualizer.csproj /t:Rebuild /p:Tests=true /nologo /verbosity:minimal || exit /b 1
  bin\Tests\Tests.exe || exit /b 1
)
"%BUILD%" SacredEqualizer.csproj /t:Rebuild /nologo /verbosity:minimal || exit /b 1
exit /b 0
:missing
echo Install Visual Studio Build Tools with .NET desktop development and .NET Framework 4.8 targeting pack.
exit /b 1

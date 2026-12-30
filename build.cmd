@echo off
setlocal
cd /d "%~dp0"
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto missing
for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.Component.MSBuild -property installationPath`) do set "BUILD=%%i\MSBuild\Current\Bin\MSBuild.exe"
if not exist "%BUILD%" goto missing
for /f "delims=" %%i in ('dir /b /ad /o-n "%ProgramFiles(x86)%\Windows Kits\10\UnionMetadata\10.*"') do if not defined SdkVersion set "SdkVersion=%%i"
if not defined SdkVersion echo Windows 10/11 SDK required
if not exist bin mkdir bin
call native\build.cmd %1 || exit /b 1
if not exist bin\naudio.zip (
  curl.exe --proto "=https" -fL https://api.nuget.org/v3-flatcontainer/naudio/1.10.0/naudio.1.10.0.nupkg -o bin\naudio.zip || exit /b 1
)
powershell.exe -NoProfile -Command "if ((Get-FileHash 'bin\naudio.zip').Hash -ne 'E4A80EED41DAD794695F9C114432DE4667D20BDFA80825AA94D159708CF29217') {throw 'NAudio checksum mismatch'}" || exit /b 1
tar -xf bin\naudio.zip -C bin lib/net35/NAudio.dll || exit /b 1
if /i "%~1"=="test" (
  "%BUILD%" SacredEqualizer.csproj /t:Rebuild /p:Tests=true /nologo /verbosity:minimal || exit /b 1
  bin\Tests\Tests.exe || exit /b 1
)
"%BUILD%" SacredEqualizer.csproj /t:Rebuild /nologo /verbosity:minimal || exit /b 1
exit /b 0
:missing
echo Install Visual Studio Build Tools with .NET desktop development and .NET Framework 4.8 targeting pack.
exit /b 1

@echo off
setlocal
cd /d "%~dp0"
if /i not "%~1"=="package" (
  call build.cmd || exit /b 1
)
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.Component.MSBuild -property installationPath`) do set "BUILD=%%i\MSBuild\Current\Bin\MSBuild.exe"
if not exist "%BUILD%" exit /b 1
if not exist bin\tools\wix.exe (
  dotnet tool install wix --version 4.0.6 --tool-path bin\tools --allow-roll-forward --source https://api.nuget.org/v3/index.json || exit /b 1
)
for /f %%V in ('powershell.exe -NoProfile -Command "[Reflection.AssemblyName]::GetAssemblyName((Resolve-Path 'bin\Release\SacredEqualizer.exe').Path).Version.ToString(3)"') do set "APPVER=%%V"
if not defined APPVER exit /b 1
for /f "tokens=1,2,3 delims=." %%i in ("%APPVER%") do (
  set "MAJOR=0000%%i"
  set "MINOR=0000%%j"
  set "PATCH=00000%%k"
)
set "PRODUCT=2F70E94D-C696-4421-B80B-%MAJOR:~-3%%MINOR:~-4%%PATCH:~-5%"
"%BUILD%" installer\Setup.csproj /t:Rebuild /p:Uninstaller=true /p:AppVersion=%APPVER% /nologo /verbosity:minimal || exit /b 1
copy /y bin\Uninstall\Uninstall.exe .\Uninstall.exe >nul || exit /b 1
bin\tools\wix.exe build installer\Package.wxs -arch x86 -d Scope=perUser -d Version=%APPVER% -d ProductCode=%PRODUCT% -out bin\Setup\SacredEqualizer.msi || exit /b 1
bin\tools\wix.exe build installer\Package.wxs -arch x86 -d Scope=perMachine -d Version=%APPVER% -d ProductCode=%PRODUCT:B80B=B80C% -out bin\Setup\Machine.msi || exit /b 1
"%BUILD%" installer\Setup.csproj /t:Rebuild /p:AppVersion=%APPVER% /nologo /verbosity:minimal || exit /b 1
copy /y bin\Setup\SacredEqualizerSetup.exe .\SacredEqualizerSetup.exe >nul || (
  copy /y bin\Setup\SacredEqualizerSetup.exe .\SacredEqualizerSetup-%APPVER%.exe >nul || exit /b 1
  echo Original setup in use. New build: %CD%\SacredEqualizerSetup-%APPVER%.exe
  exit /b 0
)
echo Setup ready: %CD%\SacredEqualizerSetup.exe

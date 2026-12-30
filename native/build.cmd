@echo off
setlocal
cd /d "%~dp0.."
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VC=%%i\VC\Auxiliary\Build\vcvars64.bat"
if not defined VC (echo Install the Visual Studio x64 C++ build tools. & exit /b 1)
call "%VC%" >nul || exit /b 1
if not exist bin\native mkdir bin\native
cl /nologo /std:c++17 /W4 /WX /MT /O2 /fp:precise /EHsc /LD /Fo:bin\native\SacredMaster.obj native\SacredMaster.cpp /link /Brepro /IMPLIB:bin\native\SacredMaster3.lib /OUT:bin\native\SacredMaster3.dll || exit /b 1
if /i "%~1"=="test" (
  cl /nologo /std:c++17 /W4 /WX /MT /O2 /EHsc /Fo:bin\native\MasterTests.obj /Fe:bin\native\MasterTests.exe native\MasterTests.cpp bin\native\SacredMaster3.lib || exit /b 1
  bin\native\MasterTests.exe || exit /b 1
)
exit /b 0

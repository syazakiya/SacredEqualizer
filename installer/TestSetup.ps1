# Integration test: temporarily registers the per-user MSI, then removes it.
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
$assembly=[Reflection.Assembly]::LoadFile((Join-Path $root 'SacredEqualizerSetup.exe'))
$pkg=$assembly.GetType('SacredSetup.Package')
$msi=New-Object -ComObject WindowsInstaller.Installer
$db=$msi.OpenDatabase((Join-Path $root 'bin\Setup\SacredEqualizer.msi'),0)
$view=$db.OpenView('SELECT `Value` FROM `Property` WHERE `Property`=''ProductCode''')
$view.Execute()
$prod=$view.Fetch().StringData(1)
$path=[IO.Path]::Combine([IO.Path]::GetTempPath(),'opencode','Sacred Setup '+[Guid]::NewGuid().ToString('N'))
$target=Join-Path $path 'SacredEqualizer.exe'
$uninstall=Join-Path $path 'Uninstall.exe'
$remover=[Reflection.Assembly]::LoadFile((Join-Path $root 'Uninstall.exe')).GetType('SacredSetup.Package')
$menu=Join-Path ([Environment]::GetFolderPath('Programs')) 'Sacred Equalizer.lnk'
$desk=Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Sacred Equalizer.lnk'
$startup=Join-Path ([Environment]::GetFolderPath('Startup')) 'Sacred Equalizer.lnk'
$key='HKCU:\Software\SacredEqualizer\Setup'
if($msi.ProductState($prod) -ne -1 -or $pkg.GetProperty('Existing').GetValue($null) -or (Test-Path $key) -or (Test-Path $menu) -or (Test-Path $desk) -or (Test-Path $startup) -or (Get-Process -Name SacredEqualizer,SacredEqualizerSetup,Uninstall -ErrorAction SilentlyContinue)) {
    throw 'Test requires a clean machine without an existing installation, shortcuts or running instance.'
}
if($pkg.GetMethod('NeedsAdmin').Invoke($null,@($path.PSObject.BaseObject)) -or !$pkg.GetMethod('NeedsAdmin').Invoke($null,@('D:\Program Files\Sacred Equalizer'))){throw 'Incorrect MSI scope'}
$progress=[System.Progress[int]]::new()
$values=[object[]]@($path.PSObject.BaseObject,$true,$false,$progress.PSObject.BaseObject)
try {
    $ret=$pkg.GetMethod('Install').Invoke($null,$values)
    if($ret -ne 0){throw "Install status $ret"}
    $shell=New-Object -ComObject WScript.Shell
    if((Get-FileHash $target).Hash -ne (Get-FileHash (Join-Path $root 'bin\Release\SacredEqualizer.exe')).Hash){throw 'Installed binary mismatch'}
    if((Get-FileHash $uninstall).Hash -ne (Get-FileHash (Join-Path $root 'Uninstall.exe')).Hash){throw 'Uninstaller binary mismatch'}
    if($remover.GetMethod('FindProduct').Invoke($null,$null) -ne $prod){throw 'Uninstaller failed to locate the test product'}
    foreach($link in $menu,$desk){
        if(!(Test-Path $link)){throw "Missing shortcut $link"}
        $actual=$shell.CreateShortcut($link).TargetPath
        if($actual -ne $target){throw "Shortcut $link points to $actual instead of $target"}
    }
    if((Test-Path $startup) -or !$pkg.GetProperty('Installed').GetValue($null)){throw 'Startup or registration mismatch'}
    'Temporary install: executable, desktop and Start menu links, no startup, registration passed'
    $values[1]=$false
    $values[2]=$true
    $ret=$pkg.GetMethod('Install').Invoke($null,$values)
    if($ret -ne 0 -or (Test-Path $desk) -or !(Test-Path $menu) -or !(Test-Path $startup) -or $shell.CreateShortcut($startup).TargetPath -ne $target){throw "Reinstall failed: $ret"}
    'Reinstall with desktop disabled and startup enabled passed'
    if((Get-ItemPropertyValue -Path $key -Name Location).TrimEnd('\') -ne $path){throw 'Unexpected test install path'}
    $ret=$remover.GetMethod('Remove').Invoke($null,@($prod.PSObject.BaseObject))
    if($ret -ne 0 -or $msi.ProductState($prod) -eq 5 -or $remover.GetMethod('FindProduct').Invoke($null,$null)){throw "Custom uninstall failed: $ret"}
    foreach($item in $menu,$desk,$startup,$target,$uninstall){if(Test-Path -LiteralPath $item){throw "Uninstall left $item"}}
    'Custom uninstall passed'
} finally {
    if($msi.ProductState($prod) -eq 5 -and (Get-ItemPropertyValue -Path $key -Name Location).TrimEnd('\') -eq $path){
        $log=Join-Path $root 'bin\Setup\uninstall.log'
        $cleanup=Start-Process "$env:WINDIR\System32\msiexec.exe" -ArgumentList "/x $prod /qn /norestart /l*v `"$log`"" -PassThru -Wait
        if($cleanup.ExitCode -ne 0 -or (Test-Path $menu) -or (Test-Path $desk) -or (Test-Path $startup) -or (Test-Path $target) -or (Test-Path $uninstall) -or $msi.ProductState($prod) -eq 5){
            throw "Uninstall incomplete: $($cleanup.ExitCode). Check $path and $log"
        }
        'Uninstall passed'
    }
}

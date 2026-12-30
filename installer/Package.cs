using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.Win32;

namespace SacredSetup;

internal static class Package
{
    public const string App="Sacred Equalizer", FileName="SacredEqualizer.exe";
    public static readonly Version Version=Assembly.GetExecutingAssembly().GetName().Version;
    const string Key=@"HKEY_CURRENT_USER\Software\SacredEqualizer\Setup";
    public static string Existing=>Registry.GetValue(Key,"Location",null) as string;
    public static bool Enabled(string name)=>Registry.GetValue(Key,name,null) is int n && n==1;
    public static string DefaultFolder=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs",App);

    [DllImport("msi.dll",CharSet=CharSet.Unicode)]
    static extern int MsiQueryProductState(string product);
    // Keep the closing brace outside the format string on .NET Framework.
    static string ProductCode=>"{2F70E94D-C696-4421-B80B-"+$"{Version.Major:D3}{Version.Minor:D4}{Version.Build:D5}"+"}";
    public static bool Installed=>MsiQueryProductState(ProductCode)==5;

    public static string Validate(string folder)
    {
        if(string.IsNullOrWhiteSpace(folder) || folder.Length>210 || folder.IndexOfAny(new[]{'"','\r','\n','[',']'})>=0 ||
            folder.Length<4 || folder[1]!=':' || folder[2]!='\\') throw new ArgumentException("folderError");
        var path=Path.GetFullPath(folder).TrimEnd('\\');
        if(path.Length<=3 || new DriveInfo(path.Substring(0,3)).DriveType!=DriveType.Fixed) throw new ArgumentException("folderError");
        var target=Path.Combine(path,FileName);
        if(File.Exists(target)) {
            if(string.IsNullOrEmpty(Existing) || !string.Equals(path,Existing.TrimEnd('\\'),StringComparison.OrdinalIgnoreCase))
                throw new IOException("conflict");
            if(AssemblyName.GetAssemblyName(target).Version>Version) throw new IOException("newer");
        }
        return path;
    }

    public static int Install(string folder,bool desktop,bool startup,IProgress<int> progress)
    {
        folder=Validate(folder);
        if(Mutex.TryOpenExisting(@"Local\SacredEqualizer.Player",out var running)) {
            running.Dispose(); throw new InvalidOperationException("running");
        }
        bool maintenance=Installed;
        var features="Main"+(desktop?",Desktop":"")+(startup?",Startup":"");
        string remove=(!desktop?"Desktop,":"")+(!startup?"Startup":"");
        string options=$"INSTALLFOLDER=\"{folder}\" ADDLOCAL={features}";
        if(maintenance) options+=" REINSTALL=Main REINSTALLMODE=vomus";
        if(remove.Length>0) options+=" REMOVE="+remove.TrimEnd(',');
        progress.Report(1);
        int result=RunMsi("/i",options,()=>progress.Report(2));
        if(result==0 || result==3010) {
            var target=Path.Combine(folder,FileName);
            if(!File.Exists(target) || AssemblyName.GetAssemblyName(target).Version!=Version) throw new IOException("verifyError");
            progress.Report(3);
        }
        return result;
    }

    // The MSI owns the installed files, shortcuts, rollback and Windows uninstall entry.
    public static int RunMsi(string operation,string options,Action ready)
    {
        string temporary=Path.Combine(Path.GetTempPath(),"SacredSetup-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temporary);
        string path=Path.Combine(temporary,"SacredEqualizer.msi");
        try {
            using(var source=typeof(Package).Assembly.GetManifestResourceStream("Package.msi"))
            using(var output=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)) source.CopyTo(output);
            ready();
            var start=new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"msiexec.exe"),
                $"{operation} \"{path}\" /qn /norestart REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable {options}") {
                UseShellExecute=false,WorkingDirectory=temporary
            };
            using var process=Process.Start(start);
            process.WaitForExit();
            return process.ExitCode;
        } finally {
            try { File.Delete(path); Directory.Delete(temporary); }
            catch(IOException) { }
            catch(UnauthorizedAccessException) { }
        }
    }
}

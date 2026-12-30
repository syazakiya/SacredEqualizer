using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.ComponentModel;
using System.Text;
using Microsoft.Win32.SafeHandles;
using Microsoft.Win32;

namespace SacredSetup;

internal static class Package
{
    public const string App="Sacred Equalizer", FileName="SacredEqualizer.exe";
    public static readonly Version Version=Assembly.GetExecutingAssembly().GetName().Version;
    const string Key=@"Software\SacredEqualizer\Setup";
    const string UpgradeCode="{E184454B-217A-47C6-A335-9E32E9B15D42}";
    static object Read(bool machine,string name) {
        using var root=RegistryKey.OpenBaseKey(machine?RegistryHive.LocalMachine:RegistryHive.CurrentUser,RegistryView.Registry32);
        using var key=root.OpenSubKey(Key);
        return key?.GetValue(name);
    }
    public static bool Machine=>Read(false,"Location")==null && Read(true,"Location")!=null;
    public static string Existing=>Read(Machine,"Location") as string;
    public static bool Enabled(string name)=>Read(Machine,name) is int n && n==1;
    public static string DefaultFolder=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs",App);

    [DllImport("msi.dll",CharSet=CharSet.Unicode)]
    static extern int MsiQueryProductState(string product);
    [DllImport("msi.dll",CharSet=CharSet.Unicode)]
    static extern int MsiEnumRelatedProducts(string upgradeCode,int reserved,int index,StringBuilder code);
    [DllImport("msi.dll",CharSet=CharSet.Unicode)]
    static extern int MsiGetProductInfo(string product,string property,StringBuilder result,ref int size);
    static string Prefix(bool machine)=>machine?"{2F70E94D-C696-4421-B80C-":"{2F70E94D-C696-4421-B80B-";
    static string ProductCode=>Prefix(Machine)+$"{Version.Major:D3}{Version.Minor:D4}{Version.Build:D5}"+"}";
    public static bool Installed=>MsiQueryProductState(ProductCode)==5;

    // Never execute uninstall strings or delete a directory obtained from the registry.
    public static string FindProduct() {
        if(string.IsNullOrWhiteSpace(Existing)) return null;
        var code=new StringBuilder(39);
        for(int i=0;MsiEnumRelatedProducts(UpgradeCode,0,i,code)==0;i++) {
            var id=code.ToString();
            if(!id.StartsWith(Prefix(Machine),StringComparison.OrdinalIgnoreCase) || !Guid.TryParseExact(id,"B",out _) || MsiQueryProductState(id)!=5) continue;
            int size=256;
            var title=new StringBuilder(size);
            if(MsiGetProductInfo(id,"ProductName",title,ref size)==0 && title.ToString()==App) return id;
        }
        return null;
    }
    static void RequireClosed() {
        if(Mutex.TryOpenExisting(@"Local\SacredEqualizer.Player",out var running)) {
            running.Dispose(); throw new InvalidOperationException("running");
        }
    }
    static int Execute(string arguments,bool machine) {
        var start=new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"msiexec.exe"),
            arguments+" /qn /norestart REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable") {
            WorkingDirectory=Environment.SystemDirectory,UseShellExecute=machine
        };
        if(machine) start.Verb="runas";
        try {
            using var process=Process.Start(start);
            process.WaitForExit();
            return process.ExitCode;
        } catch(Win32Exception ex) when(ex.NativeErrorCode==1223) { return 1602; }
    }

    public static int Remove(string expected) {
        RequireClosed();
        string id=FindProduct();
        if(id==null || id!=expected) throw new InvalidOperationException("missing");
        int result=Execute("/x "+id,Machine);
        if(result==0 && MsiQueryProductState(id)==5) throw new IOException("removeError");
        return result;
    }

#if !UNINSTALL
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateFile(string path,uint access,uint share,IntPtr security,uint creation,uint flags,IntPtr template);

    public static bool NeedsAdmin(string folder) {
        if(Existing!=null) return Machine;
        var path=Path.GetFullPath(folder);
        // Program Files is a shared installation even when the setup wizard is already elevated.
        string first=path.Substring(Path.GetPathRoot(path).Length).Split('\\')[0];
        if(first.Equals("Program Files",StringComparison.OrdinalIgnoreCase) || first.Equals("Program Files (x86)",StringComparison.OrdinalIgnoreCase)) return true;
        var parent=new DirectoryInfo(path);
        bool exists=parent.Exists;
        while(parent!=null && !parent.Exists) parent=parent.Parent;
        if(parent==null) throw new ArgumentException("folderError");
        // Ask for FILE_ADD_FILE / FILE_ADD_SUBDIRECTORY on the directory without creating a probe file.
        using var handle=CreateFile(parent.FullName,exists?2u:4u,7,IntPtr.Zero,3,0x02000000,IntPtr.Zero);
        return handle.IsInvalid && Marshal.GetLastWin32Error()==5;
    }

    public static string Validate(string folder)
    {
        if(string.IsNullOrWhiteSpace(folder) || folder.Length>210 || folder.IndexOfAny(new[]{'"','\r','\n','[',']'})>=0 ||
            folder.Length<4 || folder[1]!=':' || folder[2]!='\\') throw new ArgumentException("folderError");
        var path=Path.GetFullPath(folder).TrimEnd('\\');
        if(path.Length<=3 || new DriveInfo(path.Substring(0,3)).DriveType!=DriveType.Fixed) throw new ArgumentException("folderError");
        var target=Path.Combine(path,FileName);
        if(File.Exists(Path.Combine(path,"Uninstall.exe")) && Existing==null) throw new IOException("conflict");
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
        RequireClosed();
        bool machine=NeedsAdmin(folder);
        bool maintenance=Installed;
        var features="Main"+(desktop?",Desktop":"")+(startup?",Startup":"");
        string remove=(!desktop?"Desktop,":"")+(!startup?"Startup":"");
        string options=$"INSTALLFOLDER=\"{folder}\" ADDLOCAL={features}";
        if(maintenance) options+=" REINSTALL=Main REINSTALLMODE=vomus";
        if(remove.Length>0) options+=" REMOVE="+remove.TrimEnd(',');
        progress.Report(1);
        int result=RunMsi(machine,options,()=>progress.Report(2));
        if(result==0 || result==3010) {
            var target=Path.Combine(folder,FileName);
            if(!File.Exists(target) || AssemblyName.GetAssemblyName(target).Version!=Version || !File.Exists(Path.Combine(folder,"Uninstall.exe"))) throw new IOException("verifyError");
            progress.Report(3);
        }
        return result;
    }

    // The MSI owns the installed files, shortcuts, rollback and Windows uninstall entry.
    static int RunMsi(bool machine,string options,Action ready)
    {
        string temporary=Path.Combine(Path.GetTempPath(),"SacredSetup-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temporary);
        string path=Path.Combine(temporary,"SacredEqualizer.msi");
        try {
            using(var source=typeof(Package).Assembly.GetManifestResourceStream(machine?"Machine.msi":"Package.msi"))
            using(var output=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)) source.CopyTo(output);
            ready();
            using var guard=File.OpenRead(path);
            return Execute($"/i \"{path}\" {options}",machine);
        } finally {
            try { File.Delete(path); Directory.Delete(temporary); }
            catch(IOException) { }
            catch(UnauthorizedAccessException) { }
        }
    }
#endif
}

using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace SacredEqualizer;

// The elevated helper only installs the bundled effect. No path, executable or
// profile is supplied by its caller. Configuration stays in the unelevated UI.
internal static class MasterModule
{
    internal const int Version=4;
    internal const string Name="SacredMaster4.dll";
    internal static string FileName(int version)=>version switch {
        1=>"SacredMaster1.dll",2=>"SacredMaster2.dll",3=>"SacredMaster3.dll",Version=>Name,_=>throw new ArgumentOutOfRangeException(nameof(version))
    };
    const string V1Digest="C6CCEC4E5DB78FE6579300A630039782D4A5277BE327DEC5BF916AF845D06B31";
    const string V2Digest="2AD99AFFBB5924246B20EE7FA976A78158DA78FAADB16BEEC938E828885873BF";
    const string V3Digest="6CA384C6F9B7D06FC38E1D3388838BCD1188DF4F68903F31D800DE764AF7A488";
    internal const string InstallArgument="--install-master-module";
    static readonly Lazy<byte[]> Payload=new(()=>{
        using var input=typeof(MasterModule).Assembly.GetManifestResourceStream(Name);
        using var buffer=new MemoryStream();
        input.CopyTo(buffer);
        return buffer.ToArray();
    });

    static string Destination()
    {
        if(!Environment.Is64BitProcess) return null;
        var root=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"EqualizerAPO");
        var registered=Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\EqualizerAPO","InstallPath",null) as string;
        if(!string.Equals(registered?.TrimEnd('\\'),root,StringComparison.OrdinalIgnoreCase)) return null;
        var folder=Path.Combine(root,"VSTPlugins");
        if(!Directory.Exists(folder) || !File.Exists(Path.Combine(root,"EqualizerAPO.dll")) ||
           (File.GetAttributes(root)&FileAttributes.ReparsePoint)!=0 || (File.GetAttributes(folder)&FileAttributes.ReparsePoint)!=0) return null;
        return Path.Combine(folder,Name);
    }
    internal static bool Matches(string path)
    {
        if(path==null || !File.Exists(path) || (File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0) return false;
        var bytes=Payload.Value;
        return new FileInfo(path).Length==bytes.Length && File.ReadAllBytes(path).SequenceEqual(bytes);
    }
    internal static bool Available(int version=Version)
    {
        try {
            var path=Destination();
            if(path==null) return false;
            if(version==Version) return Matches(path);
            if(version<1 || version>3) return false;
            var legacy=Path.Combine(Path.GetDirectoryName(path),FileName(version));
            if(!File.Exists(legacy) || (File.GetAttributes(legacy)&FileAttributes.ReparsePoint)!=0) return false;
            using var hash=System.Security.Cryptography.SHA256.Create();
            using var stream=File.OpenRead(legacy);
            return BitConverter.ToString(hash.ComputeHash(stream)).Replace("-","")== (version==1?V1Digest:version==2?V2Digest:V3Digest);
        } catch(IOException) { return false; }
        catch(UnauthorizedAccessException) { return false; }
    }
    internal static int Install()
    {
        try {
            var path=Destination();
            if(path==null) return 1;
            if(File.Exists(path)) return Matches(path)?0:2;
            string tmp=path+"."+Guid.NewGuid().ToString("N")+".tmp";
            var output=new FileStream(tmp,FileMode.CreateNew,FileAccess.Write,FileShare.None);
            try {
                using(output) output.Write(Payload.Value,0,Payload.Value.Length);
                if(!Matches(tmp)) return 3;
                File.Move(tmp,path);
                return 0;
            } finally { if(File.Exists(tmp)) File.Delete(tmp); }
        } catch(Exception) { return 1; }
    }
    internal static async Task<bool> EnsureInstalled()
    {
        if(Available()) return true;
        var path=Destination();
        if(path==null) return false;
        if(File.Exists(path) || Directory.Exists(path))
            throw new IOException(Lang.T("В VSTPlugins уже есть другой SacredMaster4.dll. Проверьте файл и переместите его перед повторной установкой."));
        using var process=Process.Start(new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,InstallArgument) {
            UseShellExecute=true,Verb="runas",WorkingDirectory=Environment.SystemDirectory
        });
        if(process==null) return false;
        await Task.Run(()=>process.WaitForExit());
        return process.ExitCode==0 && Available();
    }
}

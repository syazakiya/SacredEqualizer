using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Security.Cryptography;

namespace SacredEqualizer;

internal static class AudioSetup
{
    const string FileName="EqualizerAPO-x64-1.4.2.exe";
    const string Expected="7403BE7427BBE1936A40DDED082829B6E217FC4F5990FEE5CBA501F0AE055AFA";
    public static bool Supported => Environment.Is64BitOperatingSystem &&
        !string.Equals(Environment.GetEnvironmentVariable("PROCESSOR_ARCHITECTURE"),"ARM64",StringComparison.OrdinalIgnoreCase);

    public static void CopyVerified(Stream output)
    {
        using var resource=Assembly.GetExecutingAssembly().GetManifestResourceStream(FileName);
        if(resource==null) throw new InvalidDataException("В сборке отсутствует установщик Equalizer APO.");
        using var hash=SHA256.Create();
        if(BitConverter.ToString(hash.ComputeHash(resource)).Replace("-","")!=Expected)
            throw new InvalidDataException("Контрольная сумма Equalizer APO не совпадает. Установка отменена.");
        resource.Position=0;
        resource.CopyTo(output);
    }

    // Run the original interactive installer; only the installer requests elevation.
    public static void Install()
    {
        if(!Supported) throw new PlatformNotSupportedException("Встроенный установщик рассчитан на Windows x64.");
        var directory=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),"Sacred-"+Guid.NewGuid().ToString("N")));
        string path=Path.Combine(directory.FullName,FileName);
        try
        {
            using(var file=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)) CopyVerified(file);
            using var setup=Process.Start(new ProcessStartInfo(path) { UseShellExecute=true, WorkingDirectory=directory.FullName });
            setup.WaitForExit();
            if(setup.ExitCode!=0) throw new InvalidOperationException("Мастер Equalizer APO не завершил установку. Можно запустить его повторно.");
        }
        finally
        {
            try { File.Delete(path); directory.Delete(); }
            catch(IOException) { }
            catch(UnauthorizedAccessException) { }
        }
    }
}

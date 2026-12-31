using System;
using System.IO;
using System.Threading;

namespace SacredEqualizer;

internal static class ProfileFiles
{
    // File.Replace can report a sharing violation without the destination name.
    internal static bool Busy(IOException e) => (e.HResult & 0xffff) is 32 or 33 || e.InnerException is IOException inner && Busy(inner);

    public static T Retry<T>(string path,Func<T> operation,int retries=4,CancellationToken cancel=default)
    {
        for(int attempt=0;;attempt++) {
            cancel.ThrowIfCancellationRequested();
            try { return operation(); }
            catch(IOException ex) when(Busy(ex)) {
                cancel.ThrowIfCancellationRequested();
                if(attempt>=retries)
                    throw new IOException(Lang.F("Файл «{0}» занят. Закройте программу, которая его использует, и повторите действие.",Path.GetFileName(path)),ex);
                int delay=Math.Min(160,10<<attempt);
                if(cancel.CanBeCanceled) cancel.WaitHandle.WaitOne(delay);
                else Thread.Sleep(delay);
            }
        }
    }

    // Equalizer APO watches the entire config tree, including temporary files.
    // Stage outside that tree when possible, keeping replacement on one volume.
    static string StagingFolder(string path)
    {
        string config=Path.GetDirectoryName(Path.GetFullPath(path));
        string temp=Path.GetFullPath(Path.GetTempPath());
        if(!string.Equals(Path.GetPathRoot(temp),Path.GetPathRoot(config),StringComparison.OrdinalIgnoreCase) ||
           temp.StartsWith(config+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase) || !Directory.Exists(temp) ||
           (File.GetAttributes(temp)&FileAttributes.ReparsePoint)!=0) return null;
        return temp;
    }

    public static void Replace(string path,byte[] data,Action verify=null,CancellationToken cancel=default)
    {
        string folder=verify==null?null:StagingFolder(path);
        try { ReplaceFrom(folder,path,data,verify,cancel); }
        catch(IOException ex) when(folder!=null && (ex.HResult&0xffff)==17) {
            // A mount point can put two paths under the same drive letter on
            // different volumes. Retain the original atomic same-folder path.
            ReplaceFrom(null,path,data,verify,cancel);
        }
    }
    static void ReplaceFrom(string folder,string path,byte[] data,Action verify,CancellationToken cancel)
    {
        cancel.ThrowIfCancellationRequested();
        string tmp=(folder==null?path:Path.Combine(folder,"SacredEqualizer"))+"."+Guid.NewGuid().ToString("N")+".tmp";
        // Without a backup name ReplaceFile creates a ~RF*.TMP beside the
        // destination. Keep that file outside the watched tree as well.
        string backup=folder==null?null:tmp+".bak";
        FileStream file;
        try { file=new FileStream(tmp,FileMode.CreateNew,FileAccess.Write,FileShare.None); }
        catch(Exception ex) when(folder!=null && (ex is UnauthorizedAccessException || ex is DirectoryNotFoundException)) {
            ReplaceFrom(null,path,data,verify,cancel);
            return;
        }
        try {
            using(file) file.Write(data,0,data.Length);
            Retry(path,()=>{
                // Repeat the ownership check after every unsuccessful attempt.
                verify?.Invoke();
                if(verify!=null || File.Exists(path)) File.Replace(tmp,path,backup);
                else File.Move(tmp,path);
                return true;
            },verify==null?3:7,cancel);
            // Keep the original available for recovery if replacement failed.
            if(backup!=null) Clean(backup);
        } finally { Clean(tmp); }
    }
    static void Clean(string file)
    {
        try { File.Delete(file); } catch(IOException) { } catch(UnauthorizedAccessException) { }
    }
}

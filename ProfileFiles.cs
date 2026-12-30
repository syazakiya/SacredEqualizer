using System;
using System.IO;
using System.Threading;

namespace SacredEqualizer;

internal static class ProfileFiles
{
    // File.Replace can report a sharing violation without the destination name.
    internal static bool Busy(IOException e) => (e.HResult & 0xffff) is 32 or 33 || e.InnerException is IOException inner && Busy(inner);

    public static T Retry<T>(string path,Func<T> operation,int retries=4)
    {
        for(int attempt=0;;attempt++) {
            try { return operation(); }
            catch(IOException ex) when(Busy(ex)) {
                if(attempt>=retries)
                    throw new IOException(Lang.F("Файл «{0}» занят. Закройте программу, которая его использует, и повторите действие.",Path.GetFileName(path)),ex);
                Thread.Sleep(Math.Min(160,10<<attempt));
            }
        }
    }

    public static void Replace(string path,byte[] data,Action verify=null)
    {
        string tmp=path+"."+Guid.NewGuid().ToString("N")+".tmp";
        var file=new FileStream(tmp,FileMode.CreateNew,FileAccess.Write,FileShare.None);
        try {
            using(file) file.Write(data,0,data.Length);
            Retry(path,()=>{
                // Repeat the ownership check after every unsuccessful attempt.
                verify?.Invoke();
                if(verify!=null || File.Exists(path)) File.Replace(tmp,path,null);
                else File.Move(tmp,path);
                return true;
            },verify==null?3:7);
        } finally {
            try { File.Delete(tmp); } catch(IOException) { } catch(UnauthorizedAccessException) { }
        }
    }
}

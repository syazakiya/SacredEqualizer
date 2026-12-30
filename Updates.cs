using System;
using System.IO;
using System.Net.Http;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Diagnostics;
using System.Runtime.Serialization;
using System.Runtime.Serialization.Json;
using System.Threading;
using System.Threading.Tasks;

namespace SacredEqualizer;

internal static class Updates
{
    const string Project="syazakiya/SacredEqualizer";
    public const string Repository="https://github.com/"+Project;
    const string FileName="SacredEqualizer.exe";
    const int MaxSize=32*1024*1024;
    static readonly Version assembly=typeof(Updates).Assembly.GetName().Version;
    public static readonly Version Current=new(assembly.Major,assembly.Minor,assembly.Build);
    static readonly HttpClient client=new(new HttpClientHandler { UseCookies=false, AllowAutoRedirect=false }) {
        Timeout=TimeSpan.FromSeconds(8), MaxResponseContentBufferSize=512*1024
    };

    [DataContract]
    sealed class Release
    {
        [DataMember(Name="tag_name",IsRequired=true)] public string Tag {get;set;}
        [DataMember(Name="draft",IsRequired=true)] public bool Draft {get;set;}
        [DataMember(Name="prerelease",IsRequired=true)] public bool Prerelease {get;set;}
        [DataMember(Name="assets")] public Asset[] Assets {get;set;}
    }
    [DataContract]
    internal sealed class Asset
    {
        [DataMember(Name="name")] public string Name {get;set;}
        [DataMember(Name="size")] public long Size {get;set;}
        [DataMember(Name="digest")] public string Digest {get;set;}
        [DataMember(Name="browser_download_url")] public string Url {get;set;}
    }
    internal static Version Parse(Stream json)=>Parse(json,out _);
    static Version Parse(Stream json,out Asset asset)
    {
        var release=(Release)new DataContractJsonSerializer(typeof(Release)).ReadObject(json);
        if(release==null || release.Draft || release.Prerelease || string.IsNullOrWhiteSpace(release.Tag))
            throw new InvalidDataException("Нет опубликованной стабильной версии.");
        string tag=release.Tag;
        if(tag.StartsWith("v",StringComparison.OrdinalIgnoreCase)) tag=tag.Substring(1);
        if(!Version.TryParse(tag,out var v) || v.Build<0 || v.Revision>=0)
            throw new InvalidDataException("Не удалось распознать номер версии.");
        asset=release.Assets?.SingleOrDefault(a=>a.Name==FileName);
        return v;
    }
    static async Task<(Version Version,Asset File)> Fetch(CancellationToken token)
    {
        using var request=new HttpRequestMessage(HttpMethod.Get,"https://api.github.com/repos/"+Project+"/releases/latest");
        request.Headers.UserAgent.ParseAdd("SacredEqualizer/"+Current);
        request.Headers.Accept.ParseAdd("application/vnd.github+json");
        using var response=await client.SendAsync(request,token).ConfigureAwait(false);
        response.EnsureSuccessStatusCode();
        using var stream=await response.Content.ReadAsStreamAsync().ConfigureAwait(false);
        var version=Parse(stream,out var asset);
        return (version,asset);
    }
    public static async Task<Version> Latest(CancellationToken token)=>(await Fetch(token).ConfigureAwait(false)).Version;

    internal static void Verify(Asset asset,byte[] data)
    {
        using var hash=SHA256.Create();
        var digest="sha256:"+BitConverter.ToString(hash.ComputeHash(data)).Replace("-","");
        if(data.Length!=asset.Size || !string.Equals(digest,asset.Digest,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Контрольная сумма обновления не совпадает. Текущая версия сохранена.");
    }
    public static async Task<byte[]> Download(Version expected,CancellationToken token)
    {
        var release=await Fetch(token).ConfigureAwait(false);
        var file=release.File;
        string url=Repository+"/releases/download/v"+expected+"/"+FileName;
        if(release.Version!=expected || file==null || file.Url!=url || file.Size<=0 || file.Size>MaxSize || string.IsNullOrEmpty(file.Digest))
            throw new InvalidDataException("Релиз изменился или временно недоступен. Проверьте обновления ещё раз.");
        using var downloader=new HttpClient(new HttpClientHandler { UseCookies=false, AllowAutoRedirect=false }) {
            Timeout=TimeSpan.FromSeconds(45), MaxResponseContentBufferSize=MaxSize
        };
        downloader.DefaultRequestHeaders.UserAgent.ParseAdd("SacredEqualizer/"+Current);
        using var initial=await downloader.GetAsync(url,token).ConfigureAwait(false);
        byte[] data;
        if((int)initial.StatusCode is 301 or 302 or 303 or 307 or 308) {
            var target=initial.Headers.Location;
            if(target==null || !target.IsAbsoluteUri || target.Scheme!="https" || !target.IsDefaultPort ||
                !(target.Host=="release-assets.githubusercontent.com" || target.Host=="objects.githubusercontent.com"))
                throw new InvalidDataException("Неизвестный адрес загрузки. Обновление отменено.");
            using var response=await downloader.GetAsync(target,token).ConfigureAwait(false);
            response.EnsureSuccessStatusCode();
            data=await response.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
        } else {
            initial.EnsureSuccessStatusCode();
            data=await initial.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
        }
        Verify(file,data);
        return data;
    }

    public static void Restart(Version version,byte[] data)
    {
        if(version<=Current) throw new InvalidOperationException("Эта версия уже установлена.");
        string exe=Assembly.GetExecutingAssembly().Location;
        Swap(exe,version,data,()=>{
            using var process=Process.GetCurrentProcess();
            using var next=Process.Start(new ProcessStartInfo(exe,"--after-update "+process.Id) {
                WorkingDirectory=Path.GetDirectoryName(exe),UseShellExecute=false
            });
            if(next==null) throw new IOException("Не удалось запустить обновление.");
        });
    }

    internal static void Swap(string exe,Version expected,byte[] data,Action start)
    {
        string tmp=exe+"."+Guid.NewGuid().ToString("N")+".tmp";
        string backup=exe+"."+Current+".bak";
        using(var file=new FileStream(tmp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
            file.Write(data,0,data.Length); file.Flush(true);
        }
        try {
            var candidate=AssemblyName.GetAssemblyName(tmp);
            if(candidate.Name!="SacredEqualizer" || candidate.Version.ToString(3)!=expected.ToString())
                throw new InvalidDataException("Файл не соответствует версии Sacred Equalizer.");
            if(File.Exists(backup)) backup=tmp+".bak";
            File.Move(exe,backup);
            try {
                File.Move(tmp,exe);
                try { start(); }
                catch { File.Move(exe,tmp); throw; }
            } catch { File.Move(backup,exe); throw; }
        } finally { if(File.Exists(tmp)) File.Delete(tmp); }
    }
}

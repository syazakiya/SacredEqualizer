using System;
using System.IO;
using System.Linq;
using System.Globalization;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace SacredEqualizer;

// Adopt only a profile already linked by a prior Sacred Equalizer installation.
// No installer, registry writes, device changes or edits to config.txt.
internal sealed class LinkedProfile
{
    const string Header="# Sacred Equalizer: managed profile\r\n# Sacred Equalizer\r\n";
    const string State="# Controls: ";
    const string DriveMarker="# Sacred Master ";
    const string BassMarker="# Bass: shelf";
    readonly Func<int,bool> moduleAvailable;
    readonly string path,config;
    string last;
    public Mix Current {get; private set;}
    public bool ModuleReady(Mix mix)=>!mix.SystemDrive || moduleAvailable(mix.DriveVersion);
    // Older versions could store +48 dB even when only +1 dB was audible.
    // Don't silently apply the hidden remainder when a local track is opened.
    public Mix InitialMix() {
        var initial=Current.Copy();
        if(!initial.Enabled || initial.LegacyDrive) initial.Master=0;
        else if(!initial.SystemDrive) initial.Master=initial.SystemMaster;
        return initial;
    }
    public bool NeedsCorrection {get; private set;}
    public static LinkedProfile Detect()
    {
        string folder=Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\EqualizerAPO","ConfigPath",null) as string;
        if(string.IsNullOrEmpty(folder)) return null;
        string legacy=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"SacredEqualizer","settings.txt");
        return Open(folder,legacy,MasterModule.Available);
    }
    static bool Linked(string config)
    {
        if(!File.Exists(config)) return false;
        var lines=ProfileFiles.Retry(config,()=>File.ReadAllLines(config));
        int i=Array.IndexOf(lines,"Include: SacredEqualizer.txt");
        return i>0 && lines[i-1].StartsWith("# Sacred Equalizer: managed include",StringComparison.Ordinal) &&
            lines.Count(l=>l.Trim().Equals(lines[i],StringComparison.OrdinalIgnoreCase))==1;
    }
    public static LinkedProfile Open(string folder,string legacy,Func<int,bool> moduleAvailable=null)
    {
        string config=Path.Combine(folder,"config.txt");
        if(!Linked(config)) return null;
        return new LinkedProfile(config,legacy,moduleAvailable);
    }
    LinkedProfile(string config,string legacy,Func<int,bool> moduleAvailable)
    {
        this.moduleAvailable=moduleAvailable??(_=>false);
        this.config=config;
        path=Path.Combine(Path.GetDirectoryName(config),"SacredEqualizer.txt");
        last=ProfileFiles.Retry(path,()=>File.ReadAllText(path));
        var state=last.Split('\n').FirstOrDefault(l=>l.StartsWith(State,StringComparison.Ordinal));
        string saved=state==null ? File.ReadLines(legacy).FirstOrDefault() : state.Substring(State.Length).Trim();
        if(saved==null) throw new InvalidDataException("Нет сохранённых настроек системного профиля.");
        var mix=Mix.Decode(saved,preserveLegacyMaster:true);
        for(int version=1;version<=MasterModule.Version;version++) {
            if(last.StartsWith(Header+DriveMarker+version+"\r\n",StringComparison.Ordinal)) mix.DriveVersion=version;
        }
        bool Exact(Mix m) {
            if(last==Format(m,state!=null)) return true;
            // 2.1.9 also loaded V4 at 0 dB. Accept only that exact old form
            // for migration, never an arbitrary plug-in or parameter line.
            return state!=null && m.Enabled && m.DriveVersion==4 && m.Master==0 &&
                last==Render(m,true,m.SystemPreamp,oldZero:true);
        }
        bool Matches(Mix m) {
            m.LegacyBass=false;
            if(Exact(m)) return true;
            m.LegacyBass=m.Bass>0;
            return Exact(m) || (!m.SystemDrive && last==Render(m,state!=null,m.Master-m.Reserve));
        }
        if(!Matches(mix)) {
            if(state!=null) throw new InvalidDataException("Системный профиль изменён другой программой. Автоматическая запись отключена.");
            // A v1 session can leave the settings one drag step ahead of the audio file.
            Mix found=null;
            for(int b=0;b<=24 && found==null;b++) {
                var candidate=mix.Copy(); candidate.Bass=b;
                if(Matches(candidate)) found=candidate;
            }
            mix=found??throw new InvalidDataException("Системный профиль изменён другой программой. Автоматическая запись отключена.");
        }
        // First verify the exact original including its DLL and normalized Drive.
        // Keep the version marker for the upgrade button, never arm the old DSP.
        if(mix.UsesSystemEffect && !mix.LegacyDrive && !ModuleReady(mix))
            mix.SetSystemDrive(false);
        if(mix.LegacyDrive || (mix.Enabled && mix.SystemDrive && mix.Master>Mix.MaxRestoredMaster) || mix.Master<0 || last!=Format(mix,state!=null)) mix.Master=0;
        NeedsCorrection=mix.Enabled && last!=Format(mix,state!=null);
        Current=mix;
    }
    internal static string Format(Mix m,bool includeState=true) => Render(m,includeState,m.SystemPreamp);
    static string Render(Mix m,bool includeState,int preamp,bool oldZero=false)
    {
        var text=new StringBuilder(Header);
        if(m.SystemDrive) text.AppendLine(DriveMarker+m.DriveVersion);
        if(!m.Enabled) {
            // Without GraphicEQ there is no curve to infer on the next launch.
            if(m.LegacyBass && m.Bass>0) text.AppendLine(BassMarker);
            text.AppendLine("# Bypass");
        }
        else {
            text.AppendLine("Device: all").AppendLine("Stage: post-mix").AppendLine("Channel: all");
            text.AppendLine($"Preamp: {preamp} dB");
            if(m.Bass!=0 || m.Bands.Any(v=>v!=0)) {
                var points=Mix.Knots.Select((hz,i)=>hz+" "+m.Gain(i).ToString("0.##",CultureInfo.InvariantCulture));
                text.AppendLine("GraphicEQ: "+string.Join("; ",points));
            }
            if(m.UsesSystemEffect || oldZero) {
                string drive=(Math.Min(Mix.MaxMaster,m.Master)/(double)Mix.MaxMaster).ToString("0.########",CultureInfo.InvariantCulture);
                text.AppendLine("VSTPlugin: Library "+MasterModule.FileName(m.DriveVersion)+" Drive "+drive);
            }
        }
        if(includeState) text.AppendLine(State+m.Encode());
        return text.ToString();
    }
    void Verify(string expected)
    {
        if(!Linked(config) || (File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0 || File.ReadAllText(path)!=expected)
            throw new IOException("Системный профиль изменился. Перезапустите Sacred Equalizer для синхронизации.");
    }
    // APO watches the entire config directory. It can start a reload on the
    // temporary file, before the atomic replacement has finished. Re-notify it
    // once after bypass or reducing drive, only for a still-owned profile.
    public void NotifyBypass()
    {
        if(!Current.Enabled) NotifyChange();
    }
    internal void NotifyChange()
    {
        // Current contains the proposed reset until the user accepts it. Do not
        // make the host reload a stale effect from the original file.
        if(NeedsCorrection) throw new IOException("Системный профиль изменился. Перезапустите Sacred Equalizer для синхронизации.");
        ProfileFiles.Retry(path,()=>{
            Verify(last);
            VerifyModule(Current);
            File.SetLastWriteTimeUtc(path,DateTime.UtcNow);
            return true;
        });
    }
    internal async Task BypassOnExit(Mix latest)
    {
        var off=latest.Copy();
        off.Enabled=false;
        // A reader can hold the old file across several normal edit retries.
        // Retry only sharing violations; ownership checks still run every time.
        for(int attempt=0;;attempt++) {
            try {
                await Task.Run(()=>Apply(off)).ConfigureAwait(false);
                await Task.Delay(120).ConfigureAwait(false);
                await Task.Run(NotifyBypass).ConfigureAwait(false);
                return;
            } catch(IOException ex) when(attempt<3 && ProfileFiles.Busy(ex)) {
                await Task.Delay(150*(attempt+1)).ConfigureAwait(false);
            }
        }
    }
    void VerifyModule(Mix mix)
    {
        // The zero-gain escape path must work even with a missing or changed DLL.
        if(mix.UsesSystemEffect && (mix.LegacyDrive || !ModuleReady(mix)))
            throw new IOException(Lang.T("Модуль Sacred Master недоступен. Подключите его заново или отключите усилитель."));
    }
    public void Apply(Mix mix,CancellationToken cancel=default)
    {
        void VerifyWrite() {
            cancel.ThrowIfCancellationRequested();
            Verify(last); VerifyModule(mix);
            cancel.ThrowIfCancellationRequested();
        }
        cancel.ThrowIfCancellationRequested();
        string text=Format(mix);
        if(text!=last) {
            VerifyModule(mix);
            ProfileFiles.Replace(path,Encoding.ASCII.GetBytes(text),VerifyWrite);
        }
        else ProfileFiles.Retry(path,()=>{ VerifyWrite(); return true; });
        last=text; Current=mix; NeedsCorrection=false;
    }
}

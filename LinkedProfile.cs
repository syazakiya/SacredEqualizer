using System;
using System.IO;
using System.Linq;
using System.Globalization;
using System.Text;
using Microsoft.Win32;

namespace SacredEqualizer;

// Adopt only a profile already linked by a prior Sacred Equalizer installation.
// No installer, registry writes, device changes or edits to config.txt.
internal sealed class LinkedProfile
{
    const string Header="# Sacred Equalizer: managed profile\r\n# Sacred Equalizer\r\n";
    const string State="# Controls: ";
    readonly string path,config;
    string last;
    public Mix Current {get; private set;}
    public static LinkedProfile Detect()
    {
        string folder=Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\EqualizerAPO","ConfigPath",null) as string;
        if(string.IsNullOrEmpty(folder)) return null;
        string legacy=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"SacredEqualizer","settings.txt");
        return Open(folder,legacy);
    }
    static bool Linked(string config)
    {
        if(!File.Exists(config)) return false;
        var lines=File.ReadAllLines(config);
        int i=Array.IndexOf(lines,"Include: SacredEqualizer.txt");
        return i>0 && lines[i-1].StartsWith("# Sacred Equalizer: managed include",StringComparison.Ordinal) &&
            lines.Count(l=>l.Trim().Equals(lines[i],StringComparison.OrdinalIgnoreCase))==1;
    }
    public static LinkedProfile Open(string folder,string legacy)
    {
        string config=Path.Combine(folder,"config.txt");
        if(!Linked(config)) return null;
        return new LinkedProfile(config,legacy);
    }
    LinkedProfile(string config,string legacy)
    {
        this.config=config;
        path=Path.Combine(Path.GetDirectoryName(config),"SacredEqualizer.txt");
        last=File.ReadAllText(path);
        var state=last.Split('\n').FirstOrDefault(l=>l.StartsWith(State,StringComparison.Ordinal));
        string saved=state==null ? File.ReadLines(legacy).FirstOrDefault() : state.Substring(State.Length).Trim();
        if(saved==null) throw new InvalidDataException("Нет сохранённых настроек системного профиля.");
        var mix=Mix.Decode(saved);
        if(last!=Format(mix,state!=null)) {
            // A v1 session can leave the settings one drag step ahead of the audio file.
            Mix found=null;
            for(int b=0;b<=24 && found==null;b++) {
                var candidate=mix.Copy(); candidate.Bass=b;
                if(Format(candidate,false)==last) found=candidate;
            }
            mix=found??throw new InvalidDataException("Системный профиль изменён другой программой. Автоматическая запись отключена.");
        }
        Current=mix;
    }
    internal static string Format(Mix m,bool includeState=true)
    {
        var text=new StringBuilder(Header);
        if(!m.Enabled) text.AppendLine("# Bypass");
        else {
            text.AppendLine("Device: all").AppendLine("Stage: post-mix").AppendLine("Channel: all");
            text.AppendLine($"Preamp: {m.Preamp} dB");
            if(m.Bass!=0 || m.Bands.Any(v=>v!=0)) {
                var points=Mix.Knots.Select((hz,i)=>hz+" "+m.Gain(i).ToString("0.##",CultureInfo.InvariantCulture));
                text.AppendLine("GraphicEQ: "+string.Join("; ",points));
            }
        }
        if(includeState) text.AppendLine(State+m.Encode());
        return text.ToString();
    }
    public void Apply(Mix mix)
    {
        string text=Format(mix);
        if(text==last) return;
        string tmp=path+"."+Guid.NewGuid().ToString("N")+".tmp";
        try {
            using(var file=new FileStream(tmp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                var data=Encoding.ASCII.GetBytes(text); file.Write(data,0,data.Length);
            }
            if(!Linked(config) || (File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0 || File.ReadAllText(path)!=last)
                throw new IOException("Системный профиль изменился. Перезапустите Sacred Equalizer для синхронизации.");
            File.Replace(tmp,path,null);
            last=text; Current=mix;
        } finally { File.Delete(tmp); }
    }
}

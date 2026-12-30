using System;
using System.IO;
using System.Linq;

namespace SacredEqualizer;

internal sealed class Mix
{
    public static readonly int[] Hz = { 31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 };
    public static readonly string[] Names = { "Стандарт", "Усиленный бас", "Сильный бас", "Удар", "Вокал", "Электро" };
    // The first value is the bass dial. Presets never change master volume.
    private static readonly int[][] Tones = {
        new[] { 0,  0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
        new[] { 6,  3, 4, 2,-1,-2,-1, 0, 1, 2, 1 },
        new[] { 12, 4, 2, 0,-2,-2, 0, 0, 1, 2, 2 },
        new[] { 5, -1, 5, 4, 0,-2,-1, 2, 3, 1, 0 },
        new[] { 0, -3,-2,-1, 0, 1, 2, 3, 2, 0, 1 },
        new[] { 4,  2, 4, 1,-2,-3,-1, 1, 3, 4, 2 }
    };
    public int Bass;
    internal bool LegacyBass;
    public int Master;
    // Only an explicitly opted-in APO profile can enable the system effect.
    // Never infer it from saved controls or a preset, even at +48 dB.
    internal int DriveVersion;
    public bool SystemDrive=>DriveVersion!=0;
    // Opting in at zero is only a selection; no system effect runs yet.
    internal bool UsesSystemEffect=>Enabled && SystemDrive && Master>0;
    internal bool LegacyDrive=>SystemDrive && DriveVersion!=MasterModule.Version;
    public int[] Bands = new int[10];
    public bool Enabled = true;
    public bool Auto = true;

    public Mix Copy() => new Mix { Bass = Bass, LegacyBass=LegacyBass, Bands = (int[])Bands.Clone(), Master = Master, DriveVersion=DriveVersion, Enabled = Enabled, Auto = Auto };
    public void Tone(int index)
    {
        Bass = Tones[index][0];
        LegacyBass=false;
        Array.Copy(Tones[index], 1, Bands, 0, 10);
    }
    public bool Matches(int index) => Bass == Tones[index][0] && Bands.SequenceEqual(Tones[index].Skip(1));

    internal static readonly int[] Knots={20,31,45,63,80,100,125,160,200,250,500,1000,2000,4000,8000,16000};
    static readonly double[] Shelf={1,1,.99,.94,.8,.57,.32,.12,.03,0,0,0,0,0,0,0};
    // Centre the boost on the kick. Ease off where the manual EQ already
    // occupies the available headroom, especially a maxed-out 31 Hz band.
    static readonly double[] Punch={.35,.55,.8,1,1,.85,.56,.25,.08,0,0,0,0,0,0,0};
    internal double BassBoost(double manual)
    {
        // Taper at most 8 dB across the last 8 dB of fader travel. A higher
        // fader must never reduce the resulting gain, even at maximum bass.
        double overlap=Math.Min(1,Math.Max(0,(manual-4)/8));
        return Bass-Math.Min(8,Bass)*overlap;
    }
    internal double Gain(int i)
    {
        int hz=Knots[i],hi=Array.FindIndex(Hz,x=>x>=hz);
        double gain=Bands[hi];
        if(hi>0 && Hz[hi]!=hz) {
            double t=Math.Log((double)hz/Hz[hi-1])/Math.Log((double)Hz[hi]/Hz[hi-1]);
            gain=Bands[hi-1]*(1-t)+Bands[hi]*t;
        }
        return Math.Round(gain+(LegacyBass?Shelf[i]*Bass:Punch[i]*BassBoost(gain)),2);
    }
    public double GainAtBand(int band)=>Gain(Array.IndexOf(Knots,Hz[band]));
    public double Peak=>Enumerable.Range(0,Knots.Length).Max(Gain);
    public int Reserve => Auto && Peak > 0 ? (int)Math.Ceiling(Peak) + 1 : 0;
    public const int MaxMaster=48;
    public const int MaxRestoredMaster=6;
    public int Preamp => Math.Min(MaxMaster,Master) - Reserve;
    // Keep the EQ itself within unity, even if the optional effect fails to load.
    int FlatPreamp => Math.Min(-Reserve,-(int)Math.Ceiling(Math.Max(0,Peak)));
    public int SystemPreamp => SystemDrive?FlatPreamp:Math.Min(Preamp, -(int)Math.Ceiling(Math.Max(0,Peak)));
    // Never apply the same gain in the file player and the system effect.
    public int SystemMaster => SystemDrive?Master:SystemPreamp-FlatPreamp;
    public int SystemLevel => SystemPreamp+(SystemDrive?Master:0);
    public int LocalBoost => Math.Max(0,Master-SystemMaster);
    public void SetSystemDrive(bool on) { DriveVersion=on?MasterModule.Version:0; Master=0; }
    public bool SameProfile(Mix other)=>DriveVersion==other.DriveVersion && LegacyBass==other.LegacyBass && Encode()==other.Encode();
    public void RestoreFavorite(Mix favorite)
    {
        Bass=favorite.Bass;
        LegacyBass=favorite.LegacyBass;
        // A preset may reduce Master, never turn a stored boost back on.
        Master=!LegacyDrive && DriveVersion==favorite.DriveVersion?Math.Min(Master,favorite.Master):0;
        Auto=favorite.Auto;
        Enabled=favorite.Enabled;
        Bands=(int[])favorite.Bands.Clone();
    }
    public bool Risk => Enabled && Peak + Preamp > 0;
    public string Encode() => string.Join(",", new[] { Enabled ? 1 : 0, Auto ? 1 : 0, Bass, Master }.Concat(Bands));
    public static Mix Decode(string line,bool preserveLegacyMaster=false)
    {
        int[] p = line.Split(',').Select(int.Parse).ToArray();
        if (p.Length != 14 || p[0] < 0 || p[0] > 1 || p[1] < 0 || p[1] > 1 ||
            p[2] < 0 || p[2] > 24 || p[3] < -24 || p[3] > MaxMaster || p.Skip(4).Any(x => x < -12 || x > 12))
            throw new InvalidDataException("Неверные уровни в сохранённом профиле.");
        return new Mix { Enabled = p[0] == 1, Auto = p[1] == 1, Bass = p[2], Master = preserveLegacyMaster?p[3]:Math.Max(0,p[3]), Bands = p.Skip(4).ToArray() };
    }
}

internal sealed class Settings
{
    readonly string path;
    public Mix Current = new Mix();
    public Mix Favorite;
    public int Theme=Art.Pink,Speed=1;
    public bool Live=true;
    public bool Dots;
    public bool VolumeWarnings=true;
    public string Locale="en";
    public Settings(string file=null) {
        path=file??Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"SacredEqualizer","player.txt");
        Current.Tone(1);
    }
    public void Load()
    {
        if (!File.Exists(path)) return;
        var rows = ProfileFiles.Retry(path,()=>File.ReadAllLines(path));
        var local=Mix.Decode(rows[0]);
        // Old snapshots did not distinguish local playback from a system boost.
        // Only an explicitly local snapshot can restore positive gain on its own.
        bool knownLocal=rows.Length>3 && rows[3]=="local";
        if(!knownLocal && (local.Master>0 || rows.Length>3)) {
            local.Enabled=false;
            local.Master=0;
        }
        if(!local.Enabled || local.Master>Mix.MaxRestoredMaster) local.Master=0;
        Current=local;
        Favorite=rows.Length>1 && rows[1].Length>0?Mix.Decode(rows[1]):null;
        if(rows.Length>2) {
            var options=rows[2].Split(',');
            if(options.Length>=3) {
                if(int.TryParse(options[0],out int color) && color>=0 && color<Art.Themes.Length) Theme=color;
                if(int.TryParse(options[1],out int speed) && speed>=0 && speed<=2) Speed=speed;
                Live=options[2]!="0";
                Dots=options.Length>3 && options[3]=="1";
                VolumeWarnings=options.Length<5 || options[4]!="0";
                Locale=options.Length>5 && Lang.Codes.Contains(options[5]) ? options[5] : "en";
                if(Favorite!=null && options.Length>6) {
                    Favorite.DriveVersion=options[6] switch { "system"=>1,"system2"=>2,"system3"=>3,"system4"=>4,_=>0 };
                    Favorite.LegacyBass=options.Length>7 && options[7]=="shelf";
                }
            }
        }
    }
    public bool Linked {get;set;}
    public string Snapshot() {
        var local=Current.Copy();
        bool system=Linked || local.SystemDrive;
        // Even an older player reading just the first line must get a safe fallback.
        if(system) { local.Enabled=false; local.Master=0; }
        string version=Favorite?.DriveVersion switch { 1=>"system",2=>"system2",3=>"system3",4=>"system4",_=>"local" };
        return $"{local.Encode()}\r\n{Favorite?.Encode()}\r\n{Theme},{Speed},{(Live?1:0)},{(Dots?1:0)},{(VolumeWarnings?1:0)},{Locale},{version},"+
            (Favorite?.LegacyBass==true?"shelf":"punch")+"\r\n"+(system?"apo":"local");
    }
    public void Save(string data)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        ProfileFiles.Replace(path,System.Text.Encoding.UTF8.GetBytes(data));
    }
}

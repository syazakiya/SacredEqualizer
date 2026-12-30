using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace SacredEqualizer;

internal sealed class Mix
{
    public static readonly int[] Hz = { 31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 };
    public static readonly string[] Names = { "Ровно", "Сабвуфер", "Глубина", "Удар", "Вокал", "Электро" };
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
    public int Master;
    public int[] Bands = new int[10];
    public bool Enabled = true;
    public bool Auto = true;

    public Mix Copy() => new Mix { Bass = Bass, Bands = (int[])Bands.Clone(), Master = Master, Enabled = Enabled, Auto = Auto };
    public void Tone(int index)
    {
        Bass = Tones[index][0];
        Array.Copy(Tones[index], 1, Bands, 0, 10);
    }
    public bool Matches(int index) => Bass == Tones[index][0] && Bands.SequenceEqual(Tones[index].Skip(1));

    // Low shelf approximated with extra knots in the same log-linear GraphicEQ.
    private static readonly int[] Knots = { 20,31,45,63,80,100,125,160,200,250,500,1000,2000,4000,8000,16000 };
    private static readonly double[] Shelf = { 1,1,0.99,0.94,0.8,0.57,0.32,0.12,0.03,0,0,0,0,0,0,0 };
    public double Gain(int i)
    {
        int hz = Knots[i];
        int hi = Array.FindIndex(Hz, x => x >= hz);
        double gain = Bands[hi];
        if (hi > 0 && Hz[hi] != hz)
        {
            double t = Math.Log((double)hz / Hz[hi-1]) / Math.Log((double)Hz[hi] / Hz[hi-1]);
            gain = Bands[hi-1] * (1-t) + Bands[hi] * t;
        }
        return Math.Round(gain + Bass * Shelf[i], 2);
    }
    public double GainAtBand(int band) => Gain(Array.IndexOf(Knots,Hz[band]));
    public double Peak => Enumerable.Range(0, Knots.Length).Max(Gain);
    public int Reserve => Auto && Peak > 0 ? (int)Math.Ceiling(Peak) + 1 : 0;
    public int Preamp => Master - Reserve;
    public bool Risk => Enabled && Peak + Preamp > 0;
    public string Profile()
    {
        var text = new StringBuilder("# Sacred Equalizer\r\n");
        if (!Enabled) return text.AppendLine("# Bypass").ToString();
        text.AppendLine("Device: all").AppendLine("Stage: post-mix").AppendLine("Channel: all");
        text.AppendLine($"Preamp: {Preamp} dB");
        if (Bass != 0 || Bands.Any(x => x != 0))
        {
            var points = Knots.Select((hz, i) => hz + " " + Gain(i).ToString("0.##", CultureInfo.InvariantCulture));
            text.AppendLine("GraphicEQ: " + string.Join("; ", points));
        }
        return text.ToString();
    }
    public string Encode() => string.Join(",", new[] { Enabled ? 1 : 0, Auto ? 1 : 0, Bass, Master }.Concat(Bands));
    public static Mix Decode(string line)
    {
        int[] p = line.Split(',').Select(int.Parse).ToArray();
        if (p.Length != 14 || p[0] < 0 || p[0] > 1 || p[1] < 0 || p[1] > 1 ||
            p[2] < 0 || p[2] > 24 || p[3] < -24 || p[3] > 24 || p.Skip(4).Any(x => x < -12 || x > 12))
            throw new InvalidDataException("Неверные уровни в сохранённом профиле.");
        return new Mix { Enabled = p[0] == 1, Auto = p[1] == 1, Bass = p[2], Master = p[3], Bands = p.Skip(4).ToArray() };
    }
}

internal sealed class Settings
{
    readonly string path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "SacredEqualizer", "settings.txt");
    public Mix Current = new Mix();
    public Mix Favorite;
    public Settings() { Current.Tone(1); }
    public void Load()
    {
        if (!File.Exists(path)) return;
        var rows = File.ReadAllLines(path);
        Current = Mix.Decode(rows[0]);
        if (rows.Length > 1) Favorite = Mix.Decode(rows[1]);
    }
    public string Snapshot() => Current.Encode() + (Favorite == null ? "" : "\r\n" + Favorite.Encode());
    public void Save(string data)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllText(path + ".tmp", data);
        if (File.Exists(path)) File.Replace(path + ".tmp", path, null);
        else File.Move(path + ".tmp", path);
    }
}

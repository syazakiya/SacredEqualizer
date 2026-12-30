using System;
using System.Linq;

namespace SacredEqualizer;

internal static class SpectrumTests
{
    static void Assert(bool ok, string message)
    {
        if (!ok) throw new Exception("Spectrum: " + message);
    }

    static float[] Tone(SpectrumSource.Analyzer analyzer, int rate, double hz, double amplitude)
    {
        for (int i = 0; i < rate / 2; i++)
            analyzer.Add(amplitude * Math.Sin(2 * Math.PI * hz * i / rate));
        var bars = analyzer.Levels();
        Assert(bars.Length == 40 && bars.All(x => x >= 0 && x <= 1), "bar count and range");
        return bars;
    }

    public static void Run()
    {
        foreach (int rate in new[] { 44100, 48000, 96000 })
        {
            var analyzer = new SpectrumSource.Analyzer(rate);
            Assert(analyzer.Levels().All(x => x == 0), "initial silence");
            for (int i = 0; i < 10; i++)
            {
                double hz = 31.25 * (1 << i);
                var bars = Tone(analyzer, rate, hz, 0.5);
                Assert(Array.IndexOf(bars, bars.Max()) == 4 * i, $"{hz} Hz peak at {rate} Hz sample rate");
                Assert(bars[4 * i] > 0.88 && bars[4 * i] < 0.93, "half-scale amplitude");
            }
            var upper = Tone(analyzer, rate, 19800, 2);
            Assert(upper[39] == 1, "upper bar and overload clipping");
            Assert(Tone(analyzer, rate, 0, 0).All(x => x == 0), "silence replaces previous samples");
            Assert(upper[39] == 1, "published snapshot stays stable");
        }

        var mix = new SpectrumSource.Analyzer(48000);
        for (int i = 0; i < 24000; i++)
        {
            double t = i * 2 * Math.PI / 48000;
            mix.Add(0.5 * Math.Sin(250 * t) + 0.05 * Math.Sin(4000 * t));
        }
        var levels = mix.Levels();
        Assert(levels[12] > 0.88 && levels[28] > 0.6 && levels[20] == 0, "two separated tones");
        Assert(Math.Abs(levels[12] - levels[28] - 20.0 / 72) < 0.025, "20 dB difference");
        mix.Reset();
        mix.Add(double.NaN);
        mix.Add(double.PositiveInfinity);
        Assert(mix.Levels().All(x => x == 0), "discontinuity reset and invalid samples");
    }
}

using System;
using System.IO;
using NAudio.Wave;

namespace SacredEqualizer;

internal static class PlayerTests
{
    const int Rate = 48000;

    sealed class Signal : ISampleProvider
    {
        readonly Func<int, float> sample;
        int position;
        public WaveFormat WaveFormat { get; }

        public Signal(Func<int, float> sample, int channels = 1)
        {
            this.sample = sample;
            WaveFormat = NAudio.Wave.WaveFormat.CreateIeeeFloatWaveFormat(Rate, channels);
        }

        public int Read(float[] buffer, int offset, int count)
        {
            for (int i = 0; i < count; i++) buffer[offset + i] = sample(position++);
            return count;
        }
    }

    static void Assert(bool ok, string message)
    {
        if (!ok) throw new Exception("Player: " + message);
    }

    static float Tone(int i, int hz) => (float)(0.1 * Math.Sin(2 * Math.PI * hz * i / Rate));

    static double GainDb(Mix mix, int hz, float scale=1)
    {
        var processor = new Processor(new Signal(i => scale*Tone(i, hz)), mix);
        var samples = new float[Rate / 2];
        Assert(processor.Read(samples, 0, samples.Length) == samples.Length, "tone length");
        double sum = 0;
        // Measure complete cycles after the filters have settled.
        for (int i = samples.Length / 2; i < samples.Length; i++) sum += samples[i] * samples[i];
        return 10 * Math.Log10(sum / (samples.Length / 2) / (0.005*scale*scale));
    }

    public static void Run()
    {
        var bass = new Mix { Bass = 12, Auto = false };
        Assert(Math.Abs(GainDb(bass,72)-12)<.5 && GainDb(bass,100)>8 && GainDb(bass,32)>4, "bass kick and depth");
        var custom=Mix.Decode("1,1,0,0,12,4,2,-1,-2,-1,0,1,2,1");
        var raised=custom.Copy(); raised.Bass=6;
        double change=GainDb(raised,64)-GainDb(custom,64);
        Assert(change>5 && Math.Abs(GainDb(raised,1000)-GainDb(custom,1000))<.15,"Kick over custom sub-bass");
        Console.WriteLine($"Bass +6 on a +12 dB sub-bass curve: {change:F2} dB at 64 Hz");
        Assert(Math.Abs(GainDb(bass, 2000)) < 0.1, "bass shelf leaves treble unchanged");
        Assert(Math.Abs(GainDb(new Mix { Master = -6 }, 1000) + 6) < 0.01, "master gain");
        var compensated=new Mix { Bass=12 };
        double start=GainDb(compensated,1000);
        compensated.Master=6;
        Assert(Math.Abs(GainDb(compensated,1000,.1f)-start-6)<0.01,"quiet master independent of bass");
        var boosted=new Processor(new Signal(i=>i<1024?.0001f:1f),new Mix { Master=48 });
        var boostedSamples=new float[2048];
        boosted.Read(boostedSamples,0,boostedSamples.Length);
        Assert(boostedSamples[100]>.005 && boostedSamples[100]<.0071,"limit the contribution of high drive");
        Assert(Array.TrueForAll(boostedSamples,s=>Math.Abs(s)<=.630001),"48 dB sample limiter");
        TestSteadyLevel();
        var band = new Mix { Auto = false };
        band.Bands[5] = 6;
        Assert(Math.Abs(GainDb(band, 1000) - 6) < 0.1, "1 kHz EQ boost");
        band.Auto = true;
        Assert(Math.Abs(GainDb(band, 1000) + 1) < 0.1, "automatic headroom");

        var bypass = new Mix { Enabled = false, Master = -12, Bass = 18 };
        bypass.Bands[5] = 8;
        var processor = new Processor(new Signal(i => Tone(i, 1000)), bypass);
        var buffer = new float[2048];
        processor.Read(buffer, 0, buffer.Length);
        for (int i = 0; i < buffer.Length; i++) Assert(buffer[i] == Tone(i, 1000), "bypass");

        var live=Mix.Decode("1,1,24,48,12,4,2,-1,-2,-1,0,1,2,1");
        processor=new Processor(new Signal(i=>Tone(i,64)),live);
        processor.Read(buffer,0,buffer.Length);
        var disabled=live.Copy(); disabled.Enabled=false;
        processor.Desired=disabled;
        // Compare the raw samples after the settings crossfade.
        var tail=new float[Rate*3];
        processor.Read(tail,0,tail.Length);
        for(int i=tail.Length-2048;i<tail.Length;i++)
            Assert(Math.Abs(tail[i]-Tone(i+buffer.Length,64))<1e-6,"No residual bass after bypass");

        processor = new Processor(new Signal(i => i % 2 == 0 ? Tone(i / 2, 32) : 0, 2), bass);
        processor.Read(buffer, 0, buffer.Length);
        for (int i = 1; i < buffer.Length; i += 2) Assert(buffer[i] == 0, "channel isolation");

        var stereo = new Signal(i => i % 2 == 0 ? 0.8f : -0.2f, 2);
        processor = new Processor(stereo, new Mix { Master = 12 });
        processor.Read(buffer, 0, buffer.Length);
        for (int i = 0; i < buffer.Length; i += 2)
        {
            Assert(buffer[i]>.54 && buffer[i]<=.630001 && buffer[i]==buffer[0], "steady linked ceiling");
            Assert(Math.Abs(buffer[i + 1] + buffer[i] / 4) < 0.0001, "linked stereo gain");
        }
        processor.Desired=new Mix();
        float high=buffer[0];
        processor.Read(buffer,0,buffer.Length);
        for(int i=0;i<buffer.Length;i+=2) {
            Assert(buffer[i]<=high && buffer[i]>.54,"reset on a loud source must not cause a dip or rebound");
            high=buffer[i];
        }

        processor = new Processor(new Signal(i => 0.3f), new Mix());
        processor.Read(buffer, 0, 128);
        processor.Desired = new Mix { Master = -12 };
        processor.Read(buffer, 0, 256);
        processor.Read(buffer, 256, buffer.Length - 256);
        Assert(Math.Abs(buffer[0] - 0.3) < 0.001, "smooth start of settings change");
        for (int i = 1; i < buffer.Length; i++)
            Assert(Math.Abs(buffer[i] - buffer[i - 1]) < 0.001, "continuous gain transition");
        Assert(Math.Abs(buffer[buffer.Length - 1] - 0.3 * Math.Pow(10, -12 / 20.0)) < 0.0001,
            "new master gain reached");
        DecodeWav();
    }

    static void TestSteadyLevel()
    {
        const float quiet=.00001f;
        foreach(int db in new[]{0,6,24,48}) {
            var m=new Mix { Master=db };
            float At(int i)=>i<Rate?quiet:i<2*Rate?1:i<5*Rate?0:quiet;
            var p=new Processor(new Signal(At),m);
            var samples=new float[Rate*10];
            p.Read(samples,0,samples.Length);
            Assert(Math.Abs(20*Math.Log10(samples[0]/quiet)-db)<.001,"requested gain from first sample");
            for(int i=0;i<samples.Length;++i) {
                float expected=At(i)==0?0:At(i)==quiet?samples[0]:samples[Rate];
                Assert(samples[i]==expected && samples[i]<=.630001,"no creep before or after overload and silence");
            }
            p.Desired=new Mix();
            p.Read(samples,0,Rate);
            for(int i=Rate/50;i<Rate;++i) Assert(samples[i]==quiet,"no delayed recovery on reduction");
        }
        var malformed=new Processor(new Signal(i=>i==0?float.MaxValue:i==1?float.NaN:i==2?float.PositiveInfinity:Tone(i,1000)),new Mix{Bass=6});
        var tail=new float[Rate];
        malformed.Read(tail,0,tail.Length);
        Assert(Array.TrueForAll(tail,s=>Math.Abs(s)<=.630001) && Math.Abs(tail[Rate-12])>.01,"finite input to recursive filters and recovery");
        Console.WriteLine("Local guard: no delayed increase after overload, silence or gain reduction");
    }

    static void DecodeWav()
    {
        string path = Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString("N") + ".wav");
        var samples = new float[4800];
        for (int i = 0; i < samples.Length; i++) samples[i] = Tone(i, 1000);
        var file = new FileStream(path, FileMode.CreateNew, FileAccess.Write);
        try
        {
            using (file)
            using (var writer = new WaveFileWriter(file, new WaveFormat(Rate, 16, 1)))
                writer.WriteSamples(samples, 0, samples.Length);
            using var reader = new AudioFileReader(path);
            var processor = new Processor(reader, new Mix());
            var output = new float[samples.Length + 64];
            int n = processor.Read(output, 0, output.Length);
            Assert(n == samples.Length, "decoded length");
            for (int i = 0; i < n; i++)
                Assert(Math.Abs(output[i] - samples[i]) < 0.00005, "16-bit PCM round trip");
            Assert(processor.Read(output, 0, 64) == 0, "decoded EOF");
        }
        finally { File.Delete(path); }
    }

    public static void SilentPlayback()
    {
        string path=Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")+".wav");
        try
        {
            using(var writer=new WaveFileWriter(path,new WaveFormat(Rate,16,2)))
                writer.WriteSamples(new float[Rate*2],0,Rate*2);
            using var finished=new System.Threading.ManualResetEventSlim(false);
            using var player=new Player();
            Exception failure=null;
            player.Ended+=ex=>{ failure=ex; finished.Set(); };
            player.Open(path,new Mix());
            player.Toggle();
            Assert(player.Playing,"play");
            player.Toggle();
            Assert(!player.Playing,"pause");
            player.Seek(.5);
            player.Toggle();
            Assert(finished.Wait(4000),"playback did not finish");
            if(failure!=null) throw failure;
        }
        finally { File.Delete(path); }
    }
}

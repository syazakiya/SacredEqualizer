using System;
using System.IO;
using System.Collections.Generic;
using NAudio.Wave;
using NAudio.Wave.SampleProviders;
using NAudio.Dsp;

namespace SacredEqualizer;

// Only samples decoded from the selected track enter this signal chain.
internal sealed class Processor : ISampleProvider
{
    readonly ISampleProvider input;
    public WaveFormat WaveFormat => input.WaveFormat;
    readonly SpectrumSource.Analyzer fft;
    readonly int rate, channels;
    readonly double release;
    double limit=1;
    int untilFft, fade, fadeLength;
    public volatile Mix Desired;
    public volatile float[] Levels;
    Bank current, previous;

    sealed class Bank
    {
        public readonly Mix Settings;
        readonly BiQuadFilter[][] filters;
        readonly float gain;
        public Bank(Mix m,int channels,int rate)
        {
            Settings=m;
            gain=m.Enabled?(float)Math.Pow(10,m.Preamp/20.0):1;
            filters=new BiQuadFilter[channels][];
            for(int c=0;c<channels;c++)
            {
                var list=new List<BiQuadFilter>();
                if(m.Enabled && m.Bass>0) {
                    // Broad kick plus a smaller shelf for depth. Avoid stacking
                    // the full boost on a manually raised sub-bass band.
                    float shelf=(float)(.32*m.BassBoost(m.Bands[0]));
                    float kick=(float)m.BassBoost(m.Bands[1]);
                    if(shelf>0) list.Add(BiQuadFilter.LowShelf(rate,130,1,shelf));
                    if(kick>shelf) list.Add(BiQuadFilter.PeakingEQ(rate,73,.72f,kick-shelf));
                }
                for(int i=0;m.Enabled && i<Mix.Hz.Length;i++)
                    if(m.Bands[i]!=0 && Mix.Hz[i]<rate*.49)
                        list.Add(BiQuadFilter.PeakingEQ(rate,Mix.Hz[i],1.41f,m.Bands[i]));
                filters[c]=list.ToArray();
            }
        }
        public float Process(float sample,int c)
        {
            sample*=gain;
            foreach(var filter in filters[c]) sample=filter.Transform(sample);
            return sample;
        }
    }

    public Processor(ISampleProvider source,Mix mix)
    {
        input=source; rate=WaveFormat.SampleRate; channels=WaveFormat.Channels;
        if(channels<1 || channels>2 || rate<8000 || rate>192000)
            throw new NotSupportedException("Нужен моно- или стереофайл с частотой от 8 до 192 кГц.");
        fft=new SpectrumSource.Analyzer(rate);
        current=new Bank(Desired=mix,channels,rate);
        fadeLength=rate/50;
        release=1-Math.Exp(-1/(rate*.12));
    }
    public int Read(float[] buffer,int offset,int count)
    {
        int n=input.Read(buffer,offset,count);
        var next=Desired;
        if(next!=current.Settings && fade==0)
        {
            previous=current; current=new Bank(next,channels,rate); fade=fadeLength;
        }
        for(int i=offset;i<offset+n;i+=channels)
        {
            double peak=0,mono=0;
            for(int c=0;c<channels;c++)
            {
                float x=buffer[i+c];
                if(float.IsNaN(x)||float.IsInfinity(x)) x=0;
                float y=current.Process(x,c);
                if(fade>0) y+=(previous.Process(x,c)-y)*fade/fadeLength;
                if(float.IsNaN(y)||float.IsInfinity(y)) y=0;
                buffer[i+c]=y;
                peak=Math.Max(peak,Math.Abs(y)); mono+=y;
            }
            if(fade>0 && --fade==0) previous=null;
            // Stereo-linked sample limiter, instant attack and a 120 ms release.
            limit+=release*(1-limit);
            if(peak*limit>.98) limit=.98/peak;
            for(int c=0;c<channels;c++) buffer[i+c]*=(float)limit;
            fft.Add(mono*limit/channels);
        }
        untilFft-=n/channels;
        if(n>0 && untilFft<=0) { Levels=fft.Levels(); untilFft=rate/40; }
        return n;
    }
}

internal sealed class Player : IDisposable
{
    AudioFileReader track;
    WaveOutEvent output;
    Processor processor;
    public bool Playing => output?.PlaybackState==PlaybackState.Playing;
    public bool Loaded => track!=null;
    public float[] Levels => Playing?processor.Levels:null;
    public double Duration => track?.TotalTime.TotalSeconds??0;
    public double Position => track?.CurrentTime.TotalSeconds??0;
    public event Action<Exception> Ended;
    public void Apply(Mix m) { if(processor!=null) processor.Desired=m; }
    public void Open(string path,Mix mix)
    {
        if(!File.Exists(path)) throw new FileNotFoundException("Аудиофайл не найден.");
        Dispose();
        try
        {
            track=new AudioFileReader(path);
            if(Duration<=0) throw new InvalidDataException("Не удалось прочитать длительность записи.");
            processor=new Processor(track,mix);
            output=new WaveOutEvent { DesiredLatency=90,NumberOfBuffers=3 };
            output.Init(new SampleToWaveProvider16(processor));
            output.PlaybackStopped+=Stopped;
        }
        catch { Dispose(); throw; }
    }
    void Stopped(object sender,StoppedEventArgs args)
    {
        if(sender==output && !Playing) Ended?.Invoke(args.Exception);
    }
    public void Toggle()
    {
        if(Playing) output.Pause();
        else if(Loaded) { if(output.PlaybackState==PlaybackState.Stopped && track.Position>=track.Length) Seek(0); output.Play(); }
    }
    public void Seek(double seconds)
    {
        if(Loaded) track.CurrentTime=TimeSpan.FromSeconds(Math.Max(0,Math.Min(seconds,Duration)));
    }
    public void Dispose()
    {
        var old=output; output=null;
        if(old!=null) { old.PlaybackStopped-=Stopped; old.Dispose(); }
        track?.Dispose(); track=null; processor=null;
    }
}

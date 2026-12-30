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
    int untilFft, fade, fadeLength;
    public volatile Mix Desired;
    public volatile float[] Levels;
    Bank current, previous;

    sealed class Bank
    {
        public readonly Mix Settings;
        readonly BiQuadFilter[][] filters;
        readonly float gain;
        readonly double extra,linear;
        public Bank(Mix m,int channels,int rate)
        {
            Settings=m;
            gain=m.Enabled?(float)Math.Pow(10,(Math.Min(0,m.Master)-m.Reserve)/20.0):1;
            int master=Math.Max(0,Math.Min(Mix.MaxMaster,m.Master));
            extra=Math.Pow(10,master/20.0)-1;
            linear=Math.Min(extra,.23+.24*master/Mix.MaxMaster);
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
        float Filter(float sample,int c)
        {
            // Keep malformed floating-point audio out of recursive filters.
            if(float.IsNaN(sample) || float.IsInfinity(sample)) return 0;
            sample=Math.Max(-8,Math.Min(8,sample));
            sample*=gain;
            foreach(var filter in filters[c]) sample=filter.Transform(sample);
            return float.IsNaN(sample) || float.IsInfinity(sample)?0:sample;
        }
        static double SoftCap(double x,double knee,double ceiling)
        {
            if(x<=knee) return x;
            double above=x-knee,span=ceiling-knee;
            return knee+span*above/(span+above);
        }
        public void Frame(float[] samples,int i,out double left,out double right)
        {
            left=Filter(samples[i],0);
            right=filters.Length==2?Filter(samples[i+1],1):0;
            double peak=Math.Max(Math.Abs(left),Math.Abs(right));
            if(peak==0) return;
            // Same deterministic stereo guard as Sacred Master 4. No limiter
            // recovery during silence or after a transient. Bypass stays dry.
            double addition=peak*linear+SoftCap(peak*(extra-linear),.003,.007);
            double level=Settings.Enabled?SoftCap(peak+SoftCap(addition,.05,.07962),.40,.63):Math.Min(1,peak);
            double scale=level/peak;
            left*=scale; right*=scale;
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
            current.Frame(buffer,i,out double left,out double right);
            if(fade>0)
            {
                previous.Frame(buffer,i,out double oldL,out double oldR);
                left+=(oldL-left)*fade/fadeLength;
                right+=(oldR-right)*fade/fadeLength;
                if(--fade==0) previous=null;
            }
            buffer[i]=(float)left;
            if(channels==2) buffer[i+1]=(float)right;
            fft.Add((left+right)/channels);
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

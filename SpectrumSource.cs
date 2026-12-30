using System;
using NAudio.Dsp;

namespace SacredEqualizer;

internal static class SpectrumSource
{
    public const int Count=40;
    internal sealed class Analyzer
    {
        readonly int size, order;
        readonly float[] samples,window;
        readonly Complex[] bins;
        readonly int[] bands;
        int next;
        public Analyzer(int rate)
        {
            order=10;
            while((1<<order)*6<rate) order++;
            size=1<<order;
            samples=new float[size]; window=new float[size]; bins=new Complex[size]; bands=new int[size/2];
            for(int i=0;i<size;i++) window[i]=(float)(2*(1-Math.Cos(2*Math.PI*i/size)));
            for(int i=0;i<bands.Length;i++)
            {
                double hz=(double)i*rate/size;
                bands[i]=hz<28.66 || hz>20000 ? -1 : (int)Math.Round(hz<=16000 ? 20+4*Math.Log(hz/1000,2) : 36+3*Math.Log(hz/16000,1.25));
            }
        }
        public void Reset() => Array.Clear(samples,0,size);
        public void Add(double sample)
        {
            samples[next]=double.IsNaN(sample)||double.IsInfinity(sample)?0:(float)sample;
            next=(next+1)&(size-1);
        }
        public float[] Levels()
        {
            for(int i=0;i<size;i++) { bins[i].X=samples[(next+i)&(size-1)]*window[i]; bins[i].Y=0; }
            FastFourierTransform.FFT(true,order,bins);
            var result=new float[Count];
            for(int i=0;i<bands.Length;i++)
            {
                int b=bands[i]; if(b<0) continue;
                float power=bins[i].X*bins[i].X+bins[i].Y*bins[i].Y;
                result[b]=Math.Max(result[b],power);
            }
            for(int i=0;i<Count;i++) result[i]=(float)Math.Min(1,Math.Max(0,1+10*Math.Log10(result[i])/72));
            return result;
        }
    }
}

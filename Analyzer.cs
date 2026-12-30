using System;
using System.Windows;
using System.Windows.Media;
using System.Windows.Threading;
using static SacredEqualizer.Art;

namespace SacredEqualizer;

internal sealed class Analyzer : FrameworkElement
{
    public static readonly string[] Tints = {"#4FEAC5","#47E4DD","#4DD9F5","#5CCAFF","#76B1FF","#889FFF","#A38AFF","#B58CFF","#CE8BFF","#E696EE"};
    readonly DispatcherTimer timer = new(DispatcherPriority.Background) { Interval=TimeSpan.FromMilliseconds(32) };
    readonly float[] levels=new float[SpectrumSource.Count];
    readonly Brush[] fills=new Brush[10];
    public Func<float[]> Source;
    Mix mix;
    bool available, active, requested=true;
    public bool Live {get; private set;}=true;
    public static string Tint(int i)=>Accent==Themes[0]?Tints[i]:Accent;
    public Analyzer() { timer.Tick+=(_,_)=>Tick(); }
    public void Recolor()
    {
        for(int i=0;i<10;i++)
        {
            fills[i]=Gradient(Tint(i),"#32"+Tint(i).Substring(1),90);
            fills[i].Freeze();
        }
        InvalidateVisual();
    }
    public void Set(Mix value)
    {
        mix=value;
        if(!Live || !active) InvalidateVisual();
    }
    public void SetLive(bool live)
    {
        Live=live;
        Listen(requested);
        InvalidateVisual();
    }
    public void Listen(bool enabled)
    {
        requested=enabled;
        if(enabled && Live)
        {
            timer.Start();
        }
        else
        {
            timer.Stop();
            available=active=false; Array.Clear(levels,0,levels.Length);
        }
    }
    void Tick()
    {
        var samples=Source?.Invoke();
        bool ok=samples!=null, signal=false;
        for(int i=0;i<levels.Length;i++)
        {
            float target=ok?samples[i]:0;
            levels[i]+=(target-levels[i])*(target>levels[i]?.72f:.23f);
            signal|=levels[i]>.005f;
        }
        if(signal || active || ok!=available) InvalidateVisual();
        active=signal; available=ok;
    }
    protected override void OnRender(DrawingContext dc)
    {
        if(mix==null) return;
        bool bars=Live && active;
        var grid=new Pen(Ink("#252931"),1);
        const int x=34, top=16, h=120, spacing=55;
        string[] hz={"31","63","125","250","500","1k","2k","4k","8k","16k"};
        double ceiling=bars?0:Math.Max(12,Math.Ceiling(mix.Peak/12)*12);
        double floor=bars?-72:-12;
        double Y(double v)=>top+h*(ceiling-v)/(ceiling-floor);
        for(int i=0;i<=4;i++)
        {
            double value=ceiling-(ceiling-floor)*i/4;
            double y=Y(value);
            dc.DrawLine(value==0?new Pen(Ink("#414752"),1):grid,new Point(x,y),new Point(x+550,y));
            Label(dc,Signed((int)value),10,"#9BA3B6",15,y);
        }
        for(int i=0;i<10;i++)
        {
            double left=x+i*spacing;
            dc.DrawLine(grid,new Point(left,top),new Point(left,top+h));
            Label(dc,hz[i],11,"#ABB4C5",left+spacing*.5,152);
            for(int k=0;k<4;k++)
            {
                int index=i*4+k;
                double val=bars ? levels[index]*h : 0;
                double py=bars ? top+h-val : Y(mix.GainAtBand(i));
                double baseline=bars ? top+h : Y(0);
                double px=left+2+k*spacing/4.0;
                dc.DrawRectangle(fills[i],null,new Rect(px,Math.Min(py,baseline),10,Math.Abs(py-baseline)));
                dc.DrawRectangle(Ink(Tint(i)),null,new Rect(px,py-1,10,2));
            }
        }
    }
}

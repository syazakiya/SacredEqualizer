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
    readonly float[] peaks=new float[SpectrumSource.Count];
    readonly int[] hold=new int[SpectrumSource.Count];
    const int Rows=27;
    readonly Drawing[] columns=new Drawing[Rows+1];
    Brush cap,halo;
    bool dots;
    readonly Brush[] fills=new Brush[10];
    public Func<float[]> Source;
    Mix mix;
    bool available, active, requested, frozen;
    internal void FreezeFrame(bool value)
    {
        frozen=value;
        if(frozen) timer.Stop();
        else if(requested && Live) timer.Start();
    }
    internal bool Dots=>dots;
    public bool Live {get; private set;}=true;
    public static string Tint(int i)=>Accent==Themes[0]?Tints[i]:Accent;
    public Analyzer() { timer.Tick+=(_,_)=>Tick(); }
    public void SetDots(bool matrix) { dots=matrix; Recolor(); }
    static Color Blend(Color a,Color b,double f)=>System.Windows.Media.Color.FromRgb((byte)(a.R+(b.R-a.R)*f),(byte)(a.G+(b.G-a.G)*f),(byte)(a.B+(b.B-a.B)*f));
    public void Recolor()
    {
        for(int i=0;i<10;i++)
        {
            fills[i]=Gradient(Tint(i),"#32"+Tint(i).Substring(1),90);
            fills[i].Freeze();
        }
        bool original=Accent==Themes[0];
        var low=Art.Color(dots?"#656874":original?"#8052FF":Accent);
        var mid=Art.Color(dots?"#E0E1E5":original?"#0EE7FD":Accent);
        if(!original && !dots) low=Blend(low,Colors.Black,.6);
        var high=Art.Color(dots?"#FFFFFF":original?"#60FFE1":Accent);
        cap=Ink(dots?"#E9EAF2":original?"#FF72E5":"#FFF6FD");
        halo=new RadialGradientBrush(System.Windows.Media.Color.FromArgb(95,mid.R,mid.G,mid.B),Colors.Transparent); halo.Freeze();
        // Cache the complete lit column for each possible height, including its reflection.
        for(int height=0;height<=Rows;height++) {
            var drawing=new DrawingGroup();
            using(var ctx=drawing.Open()) {
                if(height>0 && !dots) ctx.DrawRectangle(Gradient("#36"+Accent.Substring(1),"#00000000",-90),null,new Rect(0,-height*5-14,15,height*5+14));
                for(int j=0;j<height;j++) {
                    double t=j/(Rows-1.0);
                    Color color=t<.36?Blend(low,mid,t/.36):t<.72?Blend(mid,high,(t-.36)/.36):Blend(high,Colors.White,(t-.72)/.28);
                    if(j==height-1) color=Blend(color,Colors.White,.48);
                    var brush=new SolidColorBrush(color);
                    if(dots) {
                        double r=Math.Min(2.28,1.18+(height-j)*.25);
                        ctx.DrawEllipse(brush,null,new Point(3.75,-j*5-3),r,r);
                    } else ctx.DrawRectangle(brush,null,new Rect(1.3,-j*5-4.6,12.4,3.1));
                    if(j<7) {
                        ctx.PushOpacity(.28*Math.Pow(1-j/7.0,2));
                        if(dots) ctx.DrawEllipse(brush,null,new Point(3.75,j*4+4),2,1.6);
                        else ctx.DrawRectangle(brush,null,new Rect(1.3,j*4+2,12.4,2.5));
                        ctx.Pop();
                    }
                }
            }
            drawing.Freeze(); columns[height]=drawing;
        }
        InvalidateVisual();
    }
    public void Set(Mix value)
    {
        mix=value;
        if(!Live) InvalidateVisual();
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
            if(!frozen) timer.Start();
        }
        else
        {
            timer.Stop();
            available=active=false; Array.Clear(levels,0,levels.Length); Array.Clear(peaks,0,peaks.Length);
            Array.Clear(hold,0,hold.Length); InvalidateVisual();
        }
    }
    internal void Tick()
    {
        var samples=Source?.Invoke();
        bool ok=samples!=null, signal=false;
        for(int i=0;i<levels.Length;i++)
        {
            float target=ok?Math.Min(1,Math.Max(0,(samples[i]-.12f)*1.23f)):0;
            levels[i]+=(target-levels[i])*(target>levels[i]?.72f:.23f);
            if(levels[i]>=peaks[i]) { peaks[i]=levels[i]; hold[i]=5; }
            else if(hold[i]>0) hold[i]--;
            else peaks[i]=Math.Max(levels[i],peaks[i]-.035f);
            signal|=peaks[i]>.015f;
        }
        if(signal || active || ok!=available) InvalidateVisual();
        active=signal; available=ok;
    }
    void Spectrum(DrawingContext dc)
    {
        const double floor=135;
        int count=dots?80:40;
        double step=600.0/count;
        // Keep the selected display at its zero level during silence or device startup.
        if(!active) {
            dc.PushOpacity(.48);
            for(int i=0;i<count;i++) {
                double x=(i+.5)*step;
                if(dots) dc.DrawEllipse(cap,null,new Point(x,floor-3),1.6,1.6);
                else dc.DrawRoundedRectangle(Ink(Accent),null,new Rect(x-6,floor-4,12,3),1,1);
            }
            dc.Pop();
            return;
        }
        for(int i=0;i<count;i++) {
            int bin=dots?i/2:i;
            double level=levels[bin],peak=peaks[bin];
            if(dots && i%2==1) {
                int right=Math.Min(bin+1,39);
                level=(level+levels[right])*.5; peak=(peak+peaks[right])*.5;
            }
            int height=(int)Math.Round(level*Rows);
            if(height==0 && peak<.04) continue;
            dc.PushTransform(new TranslateTransform(step*i,floor));
            dc.DrawDrawing(columns[height]);
            double top=-Math.Round(peak*Rows)*5-4;
            if(dots) dc.DrawEllipse(cap,null,new Point(step*.5,top),1.15,1.15);
            else {
                if(level>.48) dc.DrawEllipse(halo,null,new Point(7.5,-height*5),24,16);
                dc.DrawRectangle(cap,null,new Rect(1.3,top,12.4,2.1));
            }
            dc.Pop();
        }
    }
    protected override void OnRender(DrawingContext dc)
    {
        if(mix==null) return;
        if(Live) { Spectrum(dc); return; }
        var grid=new Pen(Ink("#252931"),1);
        const int x=34, top=16, h=120, spacing=55;
        string[] hz={"31","63","125","250","500","1k","2k","4k","8k","16k"};
        double ceiling=Math.Max(12,Math.Ceiling(mix.Peak/12)*12);
        double floor=-12;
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
            double py=Y(mix.GainAtBand(i)), baseline=Y(0);
            dc.DrawRectangle(fills[i],null,new Rect(left+4,Math.Min(py,baseline),spacing-8,Math.Abs(py-baseline)));
            dc.DrawRectangle(Ink(Tint(i)),null,new Rect(left+4,py-1,spacing-8,2));
        }
    }
}

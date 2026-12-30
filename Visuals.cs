using System;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Input;
using System.Windows.Media;

namespace SacredEqualizer;

internal static class Art
{
    public static Color Color(string hex) => (Color)ColorConverter.ConvertFromString(hex);
    public static SolidColorBrush Ink(string hex)
    {
        var brush = new SolidColorBrush(Color(hex));
        brush.Freeze();
        return brush;
    }
    public static LinearGradientBrush Gradient(string a, string b, double angle = 0) => new(Color(a), Color(b), angle);
    public static Pen Stroke(Brush color, double width) => new(color, width) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round };
    public static string Signed(int x) => x == 0 ? "0" : x > 0 ? "+" + x : "−" + Math.Abs(x);
    public static void Label(DrawingContext dc, string text, double size, string color, double x, double y, bool bold = false)
    {
        var f = new FormattedText(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
            new Typeface(new FontFamily("Segoe UI"), FontStyles.Normal, bold ? FontWeights.SemiBold : FontWeights.Normal, FontStretches.Normal),
            size, Ink(color), 1.0);
        dc.DrawText(f, new Point(x - f.Width / 2, y - f.Height / 2));
    }
    public static void Logo(DrawingContext dc)
    {
        dc.DrawRoundedRectangle(Gradient("#252B40", "#070818", 60), null, new Rect(0,0,64,64),16,16);
        double[] top = { 30,21,13,24,18,27,29 }, bottom = { 36,43,46,40,51,43,34 };
        for(int i = 0; i < 7; i++)
        {
            double x = 11 + i*7;
            dc.DrawLine(Stroke(Ink(new[]{"#65E9FF","#76DDFF","#92C7FF","#A8ACFF","#C59EFF","#D0A2FF","#E2AAFF"}[i]),4.4), new Point(x,top[i]),new Point(x,bottom[i]));
        }
    }
}

internal sealed class Mark : FrameworkElement
{
    protected override void OnRender(DrawingContext dc)
    {
        dc.PushTransform(new ScaleTransform(ActualWidth/64,ActualHeight/64));
        Art.Logo(dc);
        dc.Pop();
    }
}

// A static ribbon that changes shape with the two knobs, not a level meter.
internal sealed class Ribbon : FrameworkElement
{
    int bass = -1, volume;
    public void Set(int b, int v)
    {
        if (b == bass && v == volume) return;
        bass = b; volume = v; InvalidateVisual();
    }
    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        var spectrum = Art.Gradient("#51E3FF", "#EE91FF");
        spectrum.GradientStops.Add(new GradientStop(Art.Color("#719CFF"),.37));
        spectrum.GradientStops.Add(new GradientStop(Art.Color("#B99AFF"),.69));
        var fade = Art.Gradient("#00FFFFFF", "#00FFFFFF");
        fade.GradientStops.Add(new GradientStop(Colors.White,.21));
        fade.GradientStops.Add(new GradientStop(Colors.White,.79));
        dc.PushOpacityMask(fade);
        for(int i=0;i<3;i++)
        {
            var glow = new RadialGradientBrush(Art.Color(new[]{"#472779C5","#443859E9","#4C8943E7"}[i]), Colors.Transparent);
            dc.DrawEllipse(glow, null, new Point(w*(.27+i*.23), h*.5),w*.32,h*.52);
        }
        for(int layer=0;layer<2;layer++)
        for(int j=0;j<=42;j++)
        {
            double t = j/42.0;
            var path = new StreamGeometry();
            using(var ctx = path.Open())
            for(int k=0;k<=180;k++)
            {
                double x = k/180.0;
                double env = Math.Pow(Math.Sin(x*Math.PI),1.55);
                double a = (.19 + bass*.0025 + volume*.0015) * env;
                double y = layer == 0 ? Math.Sin(x*13.7-2.1+t*3.8)*.52 + .32*Math.Sin(19*x-t*2) :
                    Math.Sin(13.5*x-2.45+t*2.35)*(.64+t*.42) + .45*Math.Sin(23*x-5*t) + (t-.55)*.74;
                var p = new Point(x*w,h*(.50+a*y));
                if(k==0) ctx.BeginFigure(p,false,false); else ctx.LineTo(p,true,false);
            }
            path.Freeze();
            dc.PushOpacity(layer == 0 ? .14 : .24 + .49*t*t);
            dc.DrawGeometry(null, new Pen(spectrum, j==42 ? 1.6 : .79), path);
            dc.Pop();
        }
        dc.Pop();
    }
}

internal sealed class Fader : FrameworkElement
{
    readonly bool dial, bass;
    readonly int min, max;
    readonly string caption;
    public event Action<int> Adjust;
    int value;
    public int Value
    {
        get => value;
        set
        {
            this.value = value;
            AutomationProperties.SetName(this, caption + ": " + Art.Signed(value) + " дБ");
            InvalidateVisual();
        }
    }
    public Fader(string name, bool dial = false, bool bass = false)
    {
        this.dial = dial; this.bass = bass; caption = name;
        min = bass ? 0 : dial ? -24 : -12; max = dial ? 24 : 12;
        Width = dial ? 242 : 82; Height = dial ? 222 : 204;
        Focusable = true; Cursor = Cursors.ScrollNS;
        ToolTip = name + " · тяните вверх или вниз, двойной щелчок — 0 дБ";
        MouseEnter += (_,_) => InvalidateVisual(); MouseLeave += (_,_) => InvalidateVisual();
        IsKeyboardFocusedChanged += (_,_) => InvalidateVisual();
    }
    void Set(double v)
    {
        int result = Math.Max(min,Math.Min(max,(int)Math.Round(v)));
        if(result != value) Adjust?.Invoke(result);
    }
    protected override void OnKeyDown(KeyEventArgs e)
    {
        switch(e.Key)
        {
            case Key.Up: case Key.Right: Set(value+1); break;
            case Key.Down: case Key.Left: Set(value-1); break;
            case Key.Home: case Key.D0: Set(0); break;
            default: return;
        }
        e.Handled = true;
    }
    protected override void OnMouseWheel(MouseWheelEventArgs e) { Set(value + Math.Sign(e.Delta)); e.Handled = true; }
    double y0; int start;
    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        Focus(); e.Handled = true;
        if(e.ClickCount == 2) { Set(0); return; }
        y0 = e.GetPosition(this).Y; start = value;
        CaptureMouse();
        if(!dial) Set((94-y0)/6);
    }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e) { ReleaseMouseCapture(); }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        if(!IsMouseCaptured) return;
        double y = e.GetPosition(this).Y;
        Set(dial ? start+(y0-y)/(bass ? 6.5 : 4.2) : (94-y)/6);
    }
    protected override void OnRender(DrawingContext dc)
    {
        dc.DrawRectangle(Brushes.Transparent,null,new Rect(RenderSize));
        bool hover = IsMouseOver || IsKeyboardFocused;
        if(dial)
        {
            var center = new Point(121,98);
            Point At(double n,double r)
            {
                double a = (137+266*n)*Math.PI/180;
                return center + new Vector(Math.Cos(a)*r,Math.Sin(a)*r);
            }
            var accent = bass ? Art.Gradient("#43DFFF","#799BFF",-55) : Art.Gradient("#9188FF","#E592FF",-53);
            void Arc(double n, Brush brush)
            {
                if(n <= 0) return;
                var shape = new StreamGeometry();
                using(var context = shape.Open())
                {
                    context.BeginFigure(At(0,77),false,false);
                    context.ArcTo(At(n,77),new Size(77,77),0,n*266>180,SweepDirection.Clockwise,true,false);
                }
                dc.DrawGeometry(null, Art.Stroke(brush,6),shape);
            }
            double fraction = (value-min)/(double)(max-min);
            for(int i=0;i<=48;i++)
            {
                var color = i/48.0 <= fraction ? bass ? "#82CFFF" : "#CCA3FF" : "#596078";
                dc.DrawLine(Art.Stroke(Art.Ink(color),1.25),At(i/48.0,86),At(i/48.0,i%6==0 ? 92:88));
            }
            Arc(1,Art.Ink("#343849")); Arc(fraction,accent);
            var p = At(fraction,77);
            dc.DrawEllipse(Art.Ink("#30FFFFFF"),null,p,12,12);
            dc.DrawEllipse(Brushes.White,null,p,hover?7:5.5,hover?7:5.5);
            dc.DrawEllipse(Art.Gradient(hover?"#34384F":"#292D40","#141624",90), new Pen(Art.Ink(hover?"#8189A0":"#3A4055"),1),center,66,66);
            Art.Label(dc,Art.Signed(value),40,"#FFFFFF",120,86,true);
            Art.Label(dc,"дБ",15,"#BDC2D7",121,121);
            Art.Label(dc,Art.Signed(min),12,"#ABB0C8",63,170);
            Art.Label(dc,"+24",12,"#ABB0C8",179,170);
            Art.Label(dc,caption,17,"#F5F6FF",121,202,true);
        }
        else
        {
            double y = 94 - value*6;
            var blue = Art.Ink("#3276F5");
            dc.DrawLine(Art.Stroke(Art.Ink("#E1E5EF"),6),new Point(41,22),new Point(41,166));
            dc.DrawLine(Art.Stroke(blue,6),new Point(41,94),new Point(41,y));
            for(int r=14;r>=10;r--) dc.DrawEllipse(Art.Ink("#0D0E2354"),null,new Point(41,y+1.7),r,r);
            dc.DrawEllipse(Brushes.White,new Pen(hover ? blue : Art.Ink("#DCE1EA"),1),new Point(41,y),11,11);
            dc.DrawEllipse(blue,null,new Point(41,y),hover ? 5 : 3,hover ? 5 : 3);
            Art.Label(dc,caption,14,"#272C3A",41,193,true);
            Art.Label(dc,Art.Signed(value),13,value == 0 ? "#858B9B":"#2767D9",41,0,true);
        }
    }
}

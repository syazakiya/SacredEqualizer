using System;
using System.Globalization;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Input;
using System.Windows.Media;

namespace SacredEqualizer;

internal static class Art
{
    static readonly Dictionary<string,SolidColorBrush> palette = new();
    public static Color Color(string hex) => (Color)ColorConverter.ConvertFromString(hex);
    public static SolidColorBrush Ink(string hex)
    {
        if (palette.TryGetValue(hex, out var brush)) return brush;
        brush = new SolidColorBrush(Color(hex));
        brush.Freeze();
        return palette[hex]=brush;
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
        var pen = Stroke(Gradient("#3DEAD6", "#A58BFF",32),7);
        dc.DrawGeometry(null,pen,Geometry.Parse("M 4,34 L 13,34 23,11 26,50 38,15 41,54 51,30 60,30"));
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

internal sealed class Fader : FrameworkElement
{
    readonly bool dial, bass;
    readonly int min, max;
    readonly string caption;
    public event Action<int> Adjust;
    int value=int.MinValue;
    readonly string tint;
    public int Value
    {
        get => value;
        set
        {
            if(this.value == value) return;
            this.value = value;
            AutomationProperties.SetName(this, caption + ": " + Art.Signed(value) + " дБ");
            InvalidateVisual();
        }
    }
    public Fader(string name, bool dial = false, bool bass = false, int index=0)
    {
        this.dial = dial; this.bass = bass; caption = name;
        min = bass ? 0 : dial ? -24 : -12; max = dial ? 24 : 12;
        tint=Analyzer.Tints[index];
        Width = dial ? 242 : 82; Height = dial ? 222 : 204;
        Focusable = true; Cursor = Cursors.ScrollNS;
        ToolTip = name + " · тяните вверх или вниз, двойной щелчок — 0 дБ" + (dial ? " · Shift — точно" : "");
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
    double y0, position;
    internal double Drag(double from, double delta, bool fine) => Math.Max(min,Math.Min(max,from+delta/(fine?10 : bass?3.2:2.3)));
    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        Focus(); e.Handled = true;
        if(e.ClickCount == 2) { Set(0); return; }
        y0 = e.GetPosition(this).Y; position = value;
        CaptureMouse();
        if(!dial) Set((94-y0)/6);
    }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e) { ReleaseMouseCapture(); }
    protected override void OnLostMouseCapture(MouseEventArgs e) { InvalidateVisual(); }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        if(!IsMouseCaptured) return;
        double y = e.GetPosition(this).Y;
        if(!dial) { Set((94-y)/6); return; }
        position=Drag(position,y0-y,(Keyboard.Modifiers & ModifierKeys.Shift)!=0);
        y0=y;
        Set(position);
        InvalidateVisual();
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
            var accent = bass ? Art.Gradient("#38E9B8","#5AD3FF",-55) : Art.Gradient("#8873FF","#E592FF",-53);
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
            double fraction = ((IsMouseCaptured?position:value)-min)/(max-min);
            var lit=Art.Stroke(Art.Ink(bass?"#61EBD8":"#C497FF"),1.45);
            var dim=Art.Stroke(Art.Ink("#494F5B"),1.45);
            for(int i=0;i<=48;i++)
            {
                dc.DrawLine(i/48.0<=fraction?lit:dim,At(i/48.0,86),At(i/48.0,i%6==0 ? 92:88));
            }
            Arc(1,Art.Ink("#292C32")); Arc(fraction,accent);
            var p = At(fraction,77);
            dc.DrawEllipse(Art.Ink("#30FFFFFF"),null,p,12,12);
            dc.DrawEllipse(Brushes.White,null,p,hover?7:5.5,hover?7:5.5);
            dc.DrawEllipse(Art.Gradient(hover?"#3C404B":"#292C33","#0B0C10",90), new Pen(Art.Ink(hover?"#8189A0":"#43464F"),1),center,66,66);
            dc.DrawEllipse(null,new Pen(Art.Ink("#16181D"),2),center,60,60);
            dc.DrawLine(Art.Stroke(Art.Ink(bass?"#66F5DA":"#CA9BFF"),3),At(fraction,54),At(fraction,62));
            Art.Label(dc,Art.Signed(value),40,"#FFFFFF",120,86,true);
            Art.Label(dc,"дБ",15,"#BDC2D7",121,121);
            Art.Label(dc,Art.Signed(min),12,"#ABB0C8",63,170);
            Art.Label(dc,"+24",12,"#ABB0C8",179,170);
            Art.Label(dc,caption,17,"#F5F6FF",121,202,true);
        }
        else
        {
            double y = 94 - value*6;
            var accent = Art.Ink(tint);
            dc.DrawLine(Art.Stroke(Art.Ink("#353941"),6),new Point(41,22),new Point(41,166));
            dc.DrawLine(Art.Stroke(Art.Ink("#07080B"),4),new Point(41,22),new Point(41,166));
            dc.DrawLine(Art.Stroke(accent,4),new Point(41,94),new Point(41,y));
            var ticks=new Pen(Art.Ink("#464A53"),1);
            for(int i=0;i<=24;i++){
                double tickY=22+i*6;
                dc.DrawLine(ticks,new Point(i%3==0?24:28,tickY),new Point(32,tickY));
                dc.DrawLine(ticks,new Point(50,tickY),new Point(i%3==0?58:54,tickY));
            }
            dc.DrawRoundedRectangle(Art.Ink("#99000000"),null,new Rect(25,y-9,32,23),4,4);
            dc.DrawRoundedRectangle(Art.Gradient("#505460","#191B21",90),new Pen(hover?accent:Art.Ink("#686D77"),1),new Rect(26,y-10,30,20),3,3);
            dc.DrawRectangle(accent,null,new Rect(27,y-1,28,2));
            Art.Label(dc,caption,13,"#E7EBF4",41,193,true);
            Art.Label(dc,Art.Signed(value),14,tint,41,0,true);
        }
    }
}

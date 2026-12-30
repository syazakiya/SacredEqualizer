using System;
using System.Globalization;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace SacredEqualizer;

internal static class Art
{
    // The settings loader can touch Art before WPF registers the pack URI parser.
    static readonly Lazy<FontFamily> font=new(()=>new FontFamily(new Uri("pack://application:,,,/"),"./#Onest"));
    public static FontFamily InterfaceFont=>font.Value;
    public static readonly string[] Themes={"#64E5D5","#78BBFF","#B99BFF","#FF92C7","#FFA875","#F7D674","#E5E8F0"};
    public const int Pink=3;
    public static string Accent=Themes[Pink];
    public static string Shade=>Accent==Themes[Pink]?"#D679FF":Accent==Themes[0]?"#A994FF":"#C0"+Accent.Substring(1);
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
            new Typeface(InterfaceFont, FontStyles.Normal, bold ? FontWeights.SemiBold : FontWeights.Normal, FontStretches.Normal),
            size, Ink(color), 1.0);
        dc.DrawText(f, new Point(x - f.Width / 2, y - f.Height / 2));
    }
    public static void Logo(DrawingContext dc, bool small=false)
    {
        // Keep both valleys open at taskbar sizes. Round joins avoid a sharp miter at the peaks.
        var wave=Geometry.Parse("M 6,34 H 12 Q 13.5,34 14.3,32.2 L 22,11 25.5,47 38.5,17 42,53 49.7,31.8 Q 50.5,30 52,30 H 58");
        var color=Gradient("#FF9DCE","#915AFF",54);
        color.GradientStops.Add(new GradientStop(Color("#FF57AD"),.34));
        color.GradientStops.Add(new GradientStop(Color("#CE52F5"),.67));
        var pen=Stroke(color,small?7.2:6.5);
        pen.LineJoin=PenLineJoin.Round;
        dc.DrawGeometry(null,pen,wave);
    }
}

internal sealed class Mark : FrameworkElement
{
    protected override void OnRender(DrawingContext dc)
    {
        dc.PushTransform(new ScaleTransform(ActualWidth/64,ActualHeight/64));
        Art.Logo(dc,ActualWidth<=24);
        dc.Pop();
    }
}

#if !SETUP
internal sealed class Fader : FrameworkElement
{
    readonly bool dial, bass;
    readonly int min, max;
    readonly string captionKey;
    string caption;
    public event Action<int> Adjust;
    // Preview the gesture locally. Only the final position can reach the audio thread or APO.
    int? dragStart;
    Point lastPointer;
    bool? horizontal;
    double position;
    internal void BeginDrag(Point start=default)
    {
        dragStart=value; position=value; lastPointer=start;
        horizontal=bass?false:null;
    }
    internal void EndDrag(bool commit)
    {
        if(!dragStart.HasValue) return;
        int before=dragStart.Value, target=value;
        dragStart=null;
        SetLevel(before,false);
        if(commit && target!=before) Adjust?.Invoke(target);
        InvalidateVisual();
    }
    int value=int.MinValue;
    readonly int band;
    public int Speed=1;
    static readonly DependencyProperty VisualLevel=DependencyProperty.Register("VisualLevel",typeof(double),typeof(Fader),new FrameworkPropertyMetadata(0d,FrameworkPropertyMetadataOptions.AffectsRender));
    double Level=>(double)GetValue(VisualLevel);
    public void SetLevel(int target,bool animate)
    {
        if(value==target) return;
        double from=Level;
        value=target;
        AutomationProperties.SetName(this,caption+": "+Art.Signed(value)+" "+Lang.T("дБ"));
        SetValue(VisualLevel,(double)target);
        BeginAnimation(VisualLevel,animate && SystemParameters.ClientAreaAnimation ? new DoubleAnimation(from,target,TimeSpan.FromMilliseconds(220)) {
            EasingFunction=new CubicEase { EasingMode=EasingMode.EaseOut },FillBehavior=FillBehavior.Stop } : null);
    }
    public Fader(string name, bool dial = false, bool bass = false, int index=0)
    {
        this.dial = dial; this.bass = bass; captionKey = name;
        min = dial ? 0 : -12; max = dial ? (bass ? 24 : Mix.MaxMaster) : 12;
        band=index;
        Width = dial ? 242 : 82; Height = dial ? 222 : 204;
        Focusable = true; Cursor = dial && !bass?Cursors.SizeAll:Cursors.ScrollNS;
        Localize();
        MouseEnter += (_,_) => InvalidateVisual(); MouseLeave += (_,_) => InvalidateVisual();
        IsKeyboardFocusedChanged += (_,_) => InvalidateVisual();
    }
    public void Localize()
    {
        caption=dial?Lang.T(captionKey):captionKey.Replace("кГц",Lang.T("кГц"));
        ToolTip=caption+Lang.T(dial && !bass?" · тяните вверх или вправо для усиления, двойной щелчок — 0 дБ":" · тяните вверх или вниз, двойной щелчок — 0 дБ")+(dial?Lang.T(" · Shift — точно"):"");
        if(value!=int.MinValue) AutomationProperties.SetName(this,caption+": "+Art.Signed(value)+" "+Lang.T("дБ"));
        InvalidateVisual();
    }
    internal void Set(double v)
    {
        int result = Math.Max(min,Math.Min(max,(int)Math.Round(v)));
        if(result==value) return;
        if(dragStart.HasValue) SetLevel(result,false);
        else Adjust?.Invoke(result);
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
    int wheel;
    internal void Scroll(int delta)
    {
        wheel+=delta;
        int steps=wheel/120; wheel%=120;
        if(steps!=0) Set(value+steps);
    }
    protected override void OnMouseWheel(MouseWheelEventArgs e)
    {
        Scroll(e.Delta);
        e.Handled=true;
    }
    internal double Drag(double from,double delta,bool fine)
    {
        double distance=Speed==0?8:Speed==1?5:3;
        if(!bass) distance*=.75;
        return Math.Max(min,Math.Min(max,from+delta/(fine?12:distance)));
    }
    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        Focus(); e.Handled = true;
        if(e.ClickCount == 2) { Set(0); return; }
        if(!CaptureMouse()) return;
        BeginDrag(e.GetPosition(this));
        if(!dial) Set((94-lastPointer.Y)/6);
    }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if(!IsMouseCaptured) return;
        e.Handled=true;
        if(dial) MoveDrag(e.GetPosition(this),(Keyboard.Modifiers & ModifierKeys.Shift)!=0);
        ReleaseMouseCapture();
    }
    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        EndDrag(Mouse.LeftButton==MouseButtonState.Released);
        base.OnLostMouseCapture(e);
    }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        if(!IsMouseCaptured) return;
        MoveDrag(e.GetPosition(this),(Keyboard.Modifiers & ModifierKeys.Shift)!=0);
    }
    internal void MoveDrag(Point pointer,bool fine)
    {
        if(!dragStart.HasValue) return;
        if(!dial) { Set((94-pointer.Y)/6); return; }
        var delta=pointer-lastPointer;
        // Choose one axis per Master gesture. Small sideways movements during
        // a vertical drag must not add gain or reverse its direction.
        if(!horizontal.HasValue) {
            if(Math.Max(Math.Abs(delta.X),Math.Abs(delta.Y))<2) return;
            horizontal=Math.Abs(delta.X)>Math.Abs(delta.Y);
        }
        position=Drag(position,horizontal.Value?delta.X:-delta.Y,fine);
        lastPointer=pointer;
        Set(position);
        InvalidateVisual();
    }
    protected override void OnRender(DrawingContext dc)
    {
        dc.DrawRectangle(Brushes.Transparent,null,new Rect(RenderSize));
        bool hover = IsMouseOver || IsKeyboardFocused;
        if(dial)
        {
            const double radius=51;
            var center = new Point(121,102);
            Point At(double n,double r)
            {
                double a = (137+266*n)*Math.PI/180;
                return center + new Vector(Math.Cos(a)*r,Math.Sin(a)*r);
            }
            var accent = Art.Gradient(Art.Accent,Art.Shade,-55);
            void Arc(double n, Brush brush)
            {
                if(n <= 0) return;
                var shape = new StreamGeometry();
                using(var context = shape.Open())
                {
                    context.BeginFigure(At(0,radius),false,false);
                    context.ArcTo(At(n,radius),new Size(radius,radius),0,n*266>180,SweepDirection.Clockwise,true,false);
                }
                dc.DrawGeometry(null, Art.Stroke(brush,4),shape);
            }
            double fraction = ((IsMouseCaptured?position:Level)-min)/(max-min);
            Arc(1,Art.Ink("#292C32")); Arc(fraction,accent);
            var p = At(fraction,radius);
            dc.DrawEllipse(Art.Ink("#30FFFFFF"),null,p,8,8);
            dc.DrawEllipse(Brushes.White,null,p,hover?5:4,hover?5:4);
            dc.DrawEllipse(Art.Gradient(hover?"#3C404B":"#292C33","#0B0C10",90), new Pen(Art.Ink(hover?"#8189A0":"#43464F"),1),center,43,43);
            Art.Label(dc,Art.Signed(value),28,"#FFFFFF",121,94,true);
            Art.Label(dc,Lang.T("дБ"),12,"#BDC2D7",121,120);
            Art.Label(dc,Art.Signed(min),11,"#ABB0C8",82,153);
            Art.Label(dc,Art.Signed(max),11,"#ABB0C8",160,153);
            Art.Label(dc,caption,15,"#F5F6FF",121,179,true);
        }
        else
        {
            double y = 94 - Level*6;
            string tint=Analyzer.Tint(band);
            var accent = Art.Ink(tint);
            dc.DrawLine(Art.Stroke(Art.Ink("#363943"),4),new Point(41,22),new Point(41,166));
            dc.DrawLine(Art.Stroke(accent,4),new Point(41,94),new Point(41,y));
            dc.DrawRoundedRectangle(hover?accent:Art.Ink("#E1E5EF"),null,new Rect(30,y-5,22,10),5,5);
            Art.Label(dc,caption,13,"#E7EBF4",41,193,true);
            Art.Label(dc,Art.Signed(value),14,tint,41,0,true);
        }
    }
}
#endif

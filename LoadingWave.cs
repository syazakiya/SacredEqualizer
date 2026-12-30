using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Automation;

namespace SacredEqualizer;

// Keep the veil still. Only the small waveform owns an animation clock.
internal sealed class LoadingWave : Border
{
    readonly Pulse logo=new();
    public bool Active=>Visibility==Visibility.Visible;
    internal bool Animating=>logo.HasAnimatedProperties;
    public LoadingWave()
    {
        Background=Art.Ink("#DC040509");
        Child=logo;
        Visibility=Visibility.Collapsed;
    }
    public void Show(string label)
    {
        AutomationProperties.SetName(this,label);
        Visibility=Visibility.Visible;
        Animate(true);
    }
    public void Animate(bool running)
    {
        logo.BeginAnimation(Pulse.Phase,running && Active && SystemParameters.ClientAreaAnimation
            ?new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(900)){RepeatBehavior=RepeatBehavior.Forever}:null);
    }
    public void Stop()
    {
        Visibility=Visibility.Collapsed;
        Animate(false);
    }
    sealed class Pulse : FrameworkElement
    {
        internal static readonly DependencyProperty Phase=DependencyProperty.Register("Phase",typeof(double),typeof(Pulse),
            new FrameworkPropertyMetadata(.5,FrameworkPropertyMetadataOptions.AffectsRender));
        readonly Pen line=Art.Stroke(Art.Gradient("#FF9DCE","#9C68FF",25),6);
        readonly Pen glint;
        readonly TranslateTransform sweep=new();
        readonly Brush glow=new RadialGradientBrush(Art.Color("#3EFF59B8"),Art.Color("#00AD55FF"));
        public Pulse()
        {
            Width=Height=96;
            HorizontalAlignment=HorizontalAlignment.Center;
            VerticalAlignment=VerticalAlignment.Center;
            var shine=new LinearGradientBrush(Colors.Transparent,Colors.Transparent,0) {
                MappingMode=BrushMappingMode.Absolute,StartPoint=new Point(-14,0),EndPoint=new Point(14,0),Transform=sweep
            };
            shine.GradientStops.Add(new GradientStop(Art.Color("#D8FFF5FF"),.5));
            glint=Art.Stroke(shine,6);
            line.LineJoin=glint.LineJoin=PenLineJoin.Round;
            line.Freeze(); glow.Freeze();
        }
        protected override void OnRender(DrawingContext dc)
        {
            double t=(double)GetValue(Phase);
            double Amplitude(double x) {
                double a=Math.Cos(2*Math.PI*(t-.5-(x-32)/96));
                return .76+.38*a;
            }
            dc.DrawEllipse(glow,null,new Point(48,48),48,48);
            dc.PushTransform(new TranslateTransform(16,16));
            var wave=new StreamGeometry();
            using(var path=wave.Open()) {
                path.BeginFigure(new Point(5,34),false,false);
                void Line(double x,double y)=>path.LineTo(new Point(x,y),true,false);
                Line(14,34); Line(22,32-21*Amplitude(22)); Line(26,32+15*Amplitude(26));
                Line(38,32-15*Amplitude(38)); Line(42,32+21*Amplitude(42)); Line(50,30); Line(59,30);
            }
            wave.Freeze();
            sweep.X=96*t-16;
            dc.DrawGeometry(null,line,wave);
            dc.DrawGeometry(null,glint,wave);
            dc.Pop();
        }
    }
}

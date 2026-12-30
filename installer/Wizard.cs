using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shell;
using SacredEqualizer;
using static SacredEqualizer.Art;
using Forms=System.Windows.Forms;

#if UNINSTALL
[assembly: AssemblyTitle("Sacred Equalizer Uninstall")]
#else
[assembly: AssemblyTitle("Sacred Equalizer Setup")]
#endif
[assembly: AssemblyProduct("Sacred Equalizer")]

namespace SacredSetup;

internal static class Program
{
    [STAThread]
    static int Main()
    {
        using var single=new Mutex(true,@"Local\SacredEqualizer.Maintenance",out bool first);
        if(!first) { MessageBox.Show("Close the other Sacred Equalizer wizard first.",Package.App); return 1618; }
        var app=new Application();
        return app.Run(new Wizard());
    }
}

internal sealed class Spectrum : Canvas
{
    readonly ScaleTransform[] meters=new ScaleTransform[38];
    public Spectrum()
    {
        var ink=Gradient("#DA6FF9","#FF9BC6",-90);
        var reflection=Gradient("#63ED7BFF","#00EF89FA",90);
        for(int i=0;i<meters.Length;i++) {
            double x=7*i, u=i/37.0;
            double level=.5+.19*Math.Cos(20*u)+.13*Math.Sin(46*u)+.19*Math.Sin(9*u);
            double h=9+105*level*Math.Pow(Math.Sin(Math.PI*u),.65);
            var transform=meters[i]=new ScaleTransform();
            foreach(bool mirrored in new[]{false,true}) {
                var bar=new Border { Background=mirrored?reflection:ink,Width=4,Height=mirrored?h*.46:h,
                    CornerRadius=new CornerRadius(2),RenderTransform=transform,RenderTransformOrigin=new Point(.5,mirrored?0:1) };
                SetLeft(bar,x); SetTop(bar,mirrored?122:118-h); Children.Add(bar);
            }
        }
    }
    public void Animate(bool running)
    {
        for(int i=0;i<meters.Length;i++) {
            var wave=new DoubleAnimation(.68,1.1,TimeSpan.FromMilliseconds(780+210*Math.Sin(i*.59))) {
                EasingFunction=new SineEase { EasingMode=EasingMode.EaseInOut },AutoReverse=true,
                RepeatBehavior=RepeatBehavior.Forever,BeginTime=TimeSpan.FromMilliseconds(-i*94)
            };
            meters[i].BeginAnimation(ScaleTransform.ScaleYProperty,running && SystemParameters.ClientAreaAnimation?wave:null);
        }
    }
}

internal sealed class Wizard : Window
{
    const string Light="#F4F4F8",Muted="#ACB0BF",Surface="#23252E";
    internal enum Screen { Options, Installing, Done, Error }
    readonly Dictionary<string,string[]> strings=new();
    readonly string[] locales={"en","ru","es","de","fr","pt"};
    readonly string[] names={"English","Русский","Español","Deutsch","Français","Português"};
    readonly Canvas root=new() { Width=760,Height=488,Background=Ink("#101116"),ClipToBounds=true };
    readonly Canvas panel=new();
    readonly Button language,close;
    readonly TextBlock subtitle;
    readonly Border[] steps=new Border[3];
#if UNINSTALL
    string product;
    const string mode="uninstall";
#else
    const string mode="setup";
    readonly bool existing=!string.IsNullOrWhiteSpace(Package.Existing);
    string folder=Package.Existing??Package.DefaultFolder;
    bool desktop=Package.Existing==null || Package.Enabled("Desktop"),startup=Package.Enabled("Startup"),launch;
#endif
    readonly TranslateTransform transition=new();
    readonly Spectrum spectrum=new();
    Border progressBar;
    TextBlock status;
    bool reboot;
    int lang;
    Screen screen;
    string failure;
    bool busy=>screen==Screen.Installing;
    string T(string id)=>strings[id][lang+1];
    static DoubleAnimation Ease(double to,int ms=180)=>new(to,TimeSpan.FromMilliseconds(ms)) {
        EasingFunction=new CubicEase { EasingMode=EasingMode.EaseOut }
    };
    static void Tint(SolidColorBrush brush,string color) {
        var target=Art.Color(color);
        if(!SystemParameters.ClientAreaAnimation) { brush.Color=target; return; }
        brush.BeginAnimation(SolidColorBrush.ColorProperty,new ColorAnimation(target,TimeSpan.FromMilliseconds(160)));
    }
    static void Reveal(FrameworkElement element,TranslateTransform offset,double distance) {
        if(!SystemParameters.ClientAreaAnimation) return;
        var move=Ease(0,300); move.From=distance;
        offset.BeginAnimation(TranslateTransform.XProperty,move);
        var fade=Ease(1,240); fade.From=0;
        element.BeginAnimation(OpacityProperty,fade);
    }
    static T At<T>(Canvas parent,T child,double x,double y,double width=0,double height=0) where T:FrameworkElement
    {
        Canvas.SetLeft(child,x); Canvas.SetTop(child,y);
        if(width>0) child.Width=width;
        if(height>0) child.Height=height;
        parent.Children.Add(child); return child;
    }
    static TextBlock Label(Canvas parent,string text,double x,double y,double width,double size=14,string color=Light,bool bold=false)=>
        At(parent,new TextBlock { Text=text,Foreground=Ink(color),FontSize=size,FontWeight=bold?FontWeights.SemiBold:FontWeights.Normal,
            TextWrapping=TextWrapping.Wrap,LineHeight=size*1.39 },x,y,width);

    static readonly ControlTemplate rounded=MakeTemplate();
    static ControlTemplate MakeTemplate()
    {
        var edge=new FrameworkElementFactory(typeof(Border));
        edge.SetValue(Border.BackgroundProperty,new TemplateBindingExtension(BackgroundProperty));
        edge.SetValue(Border.CornerRadiusProperty,new CornerRadius(9));
        var body=new FrameworkElementFactory(typeof(ContentPresenter));
        body.SetValue(VerticalAlignmentProperty,VerticalAlignment.Center);
        body.SetValue(HorizontalAlignmentProperty,HorizontalAlignment.Center);
        edge.AppendChild(body);
        return new ControlTemplate(typeof(Button)){ VisualTree=edge };
    }
    static Button Btn(Canvas parent,string text,double x,double y,double width,Action action,bool primary=false,double height=40)
    {
        var fill=new SolidColorBrush(Art.Color(primary?Accent:Surface));
        var scale=new ScaleTransform();
        var b=At(parent,new Button { Content=text,Template=rounded,FontFamily=InterfaceFont,FontWeight=FontWeights.SemiBold,
            RenderTransform=scale,RenderTransformOrigin=new Point(.5,.5),
            Cursor=Cursors.Hand,FontSize=14,Background=fill,Foreground=Ink(primary?"#190F1A":Light) },x,y,width,height);
        void Zoom(double k) {
            if(!SystemParameters.ClientAreaAnimation) return;
            scale.BeginAnimation(ScaleTransform.ScaleXProperty,Ease(k,120));
            scale.BeginAnimation(ScaleTransform.ScaleYProperty,Ease(k,120));
        }
        b.MouseEnter+=(_,_)=>Tint(fill,primary?"#FFAFD6":"#333641");
        b.MouseLeave+=(_,_)=>{ Tint(fill,primary?Accent:Surface); Zoom(1); };
        b.PreviewMouseLeftButtonDown+=(_,_)=>Zoom(.975);
        b.LostMouseCapture+=(_,_)=>Zoom(1);
        b.Click+=(_,_)=>action(); return b;
    }
#if !UNINSTALL
    void Option(string key,int y,bool initial,Action<bool> save)
    {
        var b=Btn(panel,"",0,y,410,()=>{},false,36);
        var line=new Canvas { Width=410,Height=36,Background=Ink("#101116") };
        b.Content=line;
        Label(line,T(key),0,8,355,13.5);
        var fill=new SolidColorBrush(Art.Color(initial?Accent:"#434651"));
        var offset=new TranslateTransform(initial?18:0,0);
        At(line,new Border { Background=fill,CornerRadius=new CornerRadius(11) },370,7,40,22);
        At(line,new Border { Background=Brushes.White,CornerRadius=new CornerRadius(8),RenderTransform=offset },373,10,16,16);
        bool value=initial;
        void Paint() {
            Tint(fill,value?Accent:"#434651");
            if(SystemParameters.ClientAreaAnimation) offset.BeginAnimation(TranslateTransform.XProperty,Ease(value?18:0));
            else offset.X=value?18:0;
            AutomationProperties.SetName(b,T(key));
            AutomationProperties.SetItemStatus(b,value?"On":"Off");
        }
        b.Click+=(_,_)=>{ value=!value; save(value); Paint(); }; Paint();
    }
#endif
    public Wizard()
    {
        using var reader=new StreamReader(typeof(Wizard).Assembly.GetManifestResourceStream("Strings.tsv"));
        while(reader.ReadLine() is string line) {
            if(line.Length==0) continue;
            var row=line.Split('\t');
            if(row.Length!=7) throw new InvalidDataException(row[0]);
            strings.Add(row[0],row);
        }
        lang=Math.Max(0,Array.IndexOf(locales,CultureInfo.CurrentCulture.TwoLetterISOLanguageName));
        Title=Package.App+" · "+T(mode); WindowStyle=WindowStyle.None; ResizeMode=ResizeMode.CanMinimize;
        WindowChrome.SetWindowChrome(this,new WindowChrome { CaptionHeight=0,ResizeBorderThickness=new Thickness(0),GlassFrameThickness=new Thickness(0),UseAeroCaptionButtons=false });
        WindowStartupLocation=WindowStartupLocation.CenterScreen; Background=root.Background;
        double scale=Math.Min(1,Math.Min((SystemParameters.WorkArea.Width-20)/760,(SystemParameters.WorkArea.Height-20)/488));
        Width=760*scale; Height=488*scale;
        FontFamily=InterfaceFont; System.Windows.Documents.TextElement.SetFontFamily(root,InterfaceFont);
        Content=new Viewbox { Child=root };
        var hero=At(root,new Canvas { Background=Gradient("#1B1726","#0D0E14",88),ClipToBounds=true },0,0,268,488);
        At(hero,new System.Windows.Shapes.Ellipse { Fill=new RadialGradientBrush(Art.Color("#42AE3FBA"),Colors.Transparent) },-107,50,480,410);
        At(hero,new Mark(),89,93,90,90);
        var brand=Label(hero,Package.App,6,194,256,22,Light,true); brand.TextAlignment=TextAlignment.Center;
        subtitle=Label(hero,"",5,229,258,13,Muted); subtitle.TextAlignment=TextAlignment.Center;
        At(hero,spectrum,3,273,262,178);
        panel.RenderTransform=transition;
        Loaded+=(_,_)=>{ Reveal(panel,transition,18); spectrum.Animate(WindowState!=WindowState.Minimized); };
        StateChanged+=(_,_)=>spectrum.Animate(WindowState!=WindowState.Minimized);
        Closed+=(_,_)=>spectrum.Animate(false);
        for(int i=0;i<3;i++) steps[i]=At(hero,new Border { CornerRadius=new CornerRadius(2) },87+i*33,451,28,3);
        var drag=At(root,new Border { Background=Brushes.Transparent },0,0,552,55);
        drag.MouseLeftButtonDown+=(_,e)=>{ if(e.LeftButton==MouseButtonState.Pressed) DragMove(); };
        At(root,panel,309,63,410,406);
        language=Btn(root,"",560,13,136,OpenLanguages,false,31);
        close=Btn(root,"×",710,13,32,Close,false,31); close.FontSize=19;
        Closing+=(_,e)=>{ if(busy) e.Cancel=true; };
        PreviewKeyDown+=(_,e)=>{ if(e.Key==Key.Escape && !busy) Close(); };
        ShowScreen(Screen.Options);
    }
    void OpenLanguages()
    {
        var popup=new ContextMenu { Placement=PlacementMode.Bottom,PlacementTarget=language,FontFamily=InterfaceFont,
            Background=Ink(Surface),Foreground=Ink(Light),BorderBrush=Ink("#393B46"),MinWidth=136 };
        for(int i=0;i<names.Length;i++) {
            int index=i;
            var item=new MenuItem { Header=names[i],IsChecked=lang==i,Foreground=Ink(lang==i?Accent:Light),Padding=new Thickness(9,5,9,5) };
            item.Click+=(_,_)=>{ lang=index; ShowScreen(screen); };
            popup.Items.Add(item);
        }
        popup.IsOpen=true;
    }
#if !UNINSTALL
    void Browse()
    {
        using var dialog=new Forms.FolderBrowserDialog { Description=T("folder"),SelectedPath=Directory.Exists(folder)?folder:Path.GetDirectoryName(folder) };
        if(dialog.ShowDialog()!=Forms.DialogResult.OK) return;
        folder=dialog.SelectedPath;
        if(!string.Equals(Path.GetFileName(folder),Package.App,StringComparison.OrdinalIgnoreCase)) folder=Path.Combine(folder,Package.App);
        ShowScreen(Screen.Options);
    }
#endif
    internal void ShowScreen(Screen state,int? locale=null)
    {
        if(locale.HasValue) lang=locale.Value;
        bool back=state==Screen.Options && screen!=Screen.Options;
        screen=state; panel.Children.Clear();
        language.Content=names[lang]+"  ▾";
        Title=Package.App+" · "+T(mode);
        subtitle.Text=T(mode)+"  ·  "+Package.Version.ToString(3);
        close.ToolTip=T("close"); language.IsEnabled=close.IsEnabled=!busy;
        for(int i=0;i<steps.Length;i++) {
            string tint=i<=(state==Screen.Error?0:(int)state)?Accent:"#383443";
            if(steps[i].Background is SolidColorBrush fill && IsVisible) Tint(fill,tint);
            else steps[i].Background=new SolidColorBrush(Art.Color(tint));
        }
        if(IsVisible) Reveal(panel,transition,back?-18:18);
        if(state==Screen.Options) {
#if UNINSTALL
            product=Package.FindProduct();
            Label(panel,T(product==null?"absent":"confirm"),0,6,410,23,Light,true);
            Label(panel,T(product==null?"missing":"removeInfo"),0,69,410,14,Muted);
            if(product!=null) {
                var location=Label(panel,Package.Existing,0,144,410,13);
                location.TextWrapping=TextWrapping.NoWrap; location.TextTrimming=TextTrimming.CharacterEllipsis; location.ToolTip=location.Text;
                if(Package.Machine) Label(panel,T("allUsers"),0,178,410,12,Accent);
                Btn(panel,T("cancel"),0,354,134,Close).IsDefault=true;
                Btn(panel,T("remove"),146,354,264,Run,true);
            } else Btn(panel,T("close"),0,354,410,Close,true);
            InfoBox("keepTitle","keep",226,104);
#else
            Label(panel,T("title"),0,6,410,24,Light,true);
            Label(panel,T("description"),0,58,410,14,Muted);
            Label(panel,T("folder"),0,146,410,13,Light,true);
            var path=Label(panel,folder,12,187,existing?384:278,12.5);
            path.TextWrapping=TextWrapping.NoWrap; path.TextTrimming=TextTrimming.CharacterEllipsis; path.ToolTip=folder;
            var field=At(panel,new Border { Background=Ink("#191B22"),CornerRadius=new CornerRadius(9),BorderThickness=new Thickness(1),BorderBrush=Ink("#343540") },0,175,existing?410:302,40);
            Panel.SetZIndex(field,-1);
            if(!existing) Btn(panel,T("browse"),312,175,98,Browse);
            if(Package.NeedsAdmin(folder)) Label(panel,T("allUsers"),0,219,410,12,Accent);
            Option("desktop",253,desktop,v=>desktop=v);
            Option("startup",295,startup,v=>startup=v);
            Btn(panel,T("cancel"),0,354,134,Close);
            Btn(panel,T(Package.Installed?"repair":"install"),146,354,264,Run,true).IsDefault=true;
#endif
        } else if(state==Screen.Done) {
#if UNINSTALL
            Label(panel,T("removed"),0,6,410,23,Light,true);
            Label(panel,T(reboot?"reboot":"removedInfo"),0,74,410,14,Muted);
            InfoBox("keepTitle","keep",160,122);
            Btn(panel,T("finish"),0,354,410,Close,true).IsDefault=true;
#else
            Label(panel,T("done"),0,6,410,24,Light,true);
            Label(panel,T(reboot?"reboot":"ready"),0,57,410,14,Muted);
            InfoBox("restartTitle","restart",121,153);
            if(!reboot) Option("launch",293,launch,v=>launch=v);
            Btn(panel,T("finish"),0,354,410,Finish,true).IsDefault=true;
#endif
        } else if(state==Screen.Error) {
            Label(panel,T(mode=="setup"?"error":"removeError"),0,54,410,24,Light,true);
            Label(panel,strings.ContainsKey(failure??"")?T(failure):T("msiError")+" ("+failure+")",0,125,410,15,Muted);
            Btn(panel,T("close"),0,354,134,Close);
            Btn(panel,T("back"),146,354,264,()=>ShowScreen(Screen.Options),true);
        } else {
            Label(panel,T(mode=="setup"?"installing":"removing"),0,93,410,23,Light,true);
            status=Label(panel,T(mode=="setup"?"prepare":"removeFiles"),0,177,410,14,Muted);
            At(panel,new Border { Background=Ink(Surface),CornerRadius=new CornerRadius(4) },0,218,410,7);
            progressBar=At(panel,new Border { Background=Gradient(Accent,Shade),CornerRadius=new CornerRadius(4),Width=16 },0,218,0,7);
        }
    }
    void InfoBox(string title,string body,int top,int height)
    {
        At(panel,new Border { CornerRadius=new CornerRadius(13),Background=Ink("#241B27"),BorderBrush=Ink("#4E3249"),BorderThickness=new Thickness(1) },0,top,410,height);
        Label(panel,T(title),17,top+14,376,15,Accent,true);
        Label(panel,T(body),17,top+43,376,13,"#E4D8E3");
    }
    void Advance(double width,int duration) {
        if(SystemParameters.ClientAreaAnimation) progressBar.BeginAnimation(WidthProperty,Ease(width,duration));
        else progressBar.Width=width;
    }
    async void Run()
    {
        if(busy) return;
        ShowScreen(Screen.Installing);
        Advance(90,300);
        try {
#if UNINSTALL
            Advance(330,2400);
            int code=await Task.Run(()=>Package.Remove(product));
#else
            var progress=new Progress<int>(phase=>{
                if(!busy || phase==1) return;
                status.Text=T(phase==2?"copy":"verify");
                Advance(phase==2?330:385,phase==2?2400:160);
            });
            int code=await Task.Run(()=>Package.Install(folder,desktop,startup,progress));
#endif
            if(code==0 || code==3010) {
                reboot=code==3010;
                Advance(410,235);
                if(SystemParameters.ClientAreaAnimation) await Task.Delay(245);
                ShowScreen(Screen.Done); return;
            }
            failure=code switch {1618=>"busy",1638=>"newer",1602=>"cancelled",1605=>"missing",1603=>"access",_=>code.ToString()};
        } catch(Exception ex) { failure=strings.ContainsKey(ex.Message)?ex.Message:ex.HResult.ToString("X8"); }
        ShowScreen(Screen.Error);
    }
#if !UNINSTALL
    void Finish()
    {
        if(launch) {
            try { Process.Start(new ProcessStartInfo(Path.Combine(folder,Package.FileName)){ UseShellExecute=false,WorkingDirectory=folder }); }
            catch(Exception ex) { MessageBox.Show(this,ex.Message,Package.App); return; }
        }
        Close();
    }
#endif
    internal FrameworkElement Preview=>root;
}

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

[assembly: AssemblyTitle("Sacred Equalizer Setup")]
[assembly: AssemblyProduct("Sacred Equalizer")]

namespace SacredSetup;

internal static class Program
{
    [STAThread]
    static int Main()
    {
        using var single=new Mutex(true,@"Local\SacredEqualizer.Setup",out bool first);
        if(!first) return 1618;
        var app=new Application();
        return app.Run(new Wizard());
    }
}

internal sealed class Spectrum : FrameworkElement
{
    protected override void OnRender(DrawingContext dc)
    {
        var ink=Gradient("#DA6FF9","#FF9BC6",-90);
        for(int i=0;i<38;i++) {
            double x=7*i, u=i/37.0;
            double level=.5+.19*Math.Cos(20*u)+.13*Math.Sin(46*u)+.19*Math.Sin(9*u);
            double h=9+110*level*Math.Pow(Math.Sin(Math.PI*u),.65);
            dc.DrawRoundedRectangle(ink,null,new Rect(x,118-h,4,h),2,2);
            dc.DrawRoundedRectangle(Gradient("#63ED7BFF","#00EF89FA",90),null,new Rect(x,122,4,h*.46),2,2);
        }
    }
}

internal sealed class Wizard : Window
{
    const string Light="#F4F4F8",Muted="#ACB0BF",Surface="#23252E",Clear="#00000000";
    internal enum Screen { Options, Installing, Done, Error }
    readonly Dictionary<string,string[]> strings=new();
    readonly string[] locales={"en","ru","es","de","fr","pt"};
    readonly string[] names={"English","Русский","Español","Deutsch","Français","Português"};
    readonly Canvas root=new() { Width=760,Height=488,Background=Ink("#101116"),ClipToBounds=true };
    readonly Canvas panel=new();
    readonly Button language,close;
    readonly TextBlock subtitle;
    readonly Border[] steps=new Border[3];
    readonly bool existing=!string.IsNullOrWhiteSpace(Package.Existing);
    string folder=Package.Existing??Package.DefaultFolder;
    bool desktop=Package.Existing==null || Package.Enabled("Desktop"),startup=Package.Enabled("Startup"),launch;
    int lang;
    Screen screen;
    string failure;
    bool busy=>screen==Screen.Installing;
    string T(string id)=>strings[id][lang+1];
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
        var b=At(parent,new Button { Content=text,Template=rounded,FontFamily=InterfaceFont,FontWeight=FontWeights.SemiBold,
            Cursor=Cursors.Hand,FontSize=14,Background=Ink(primary?Accent:Surface),Foreground=Ink(primary?"#190F1A":Light) },x,y,width,height);
        b.MouseEnter+=(_,_)=>b.Background=Ink(primary?"#FFAFD6":"#333641");
        b.MouseLeave+=(_,_)=>b.Background=Ink(primary?Accent:Surface);
        b.Click+=(_,_)=>action(); return b;
    }
    void Option(string key,int y,bool initial,Action<bool> save)
    {
        var b=Btn(panel,"",0,y,410,()=>{},false,36);
        var line=new Canvas { Width=410,Height=36,Background=Ink("#101116") };
        b.Content=line;
        Label(line,T(key),0,8,355,13.5);
        var rail=At(line,new Border { CornerRadius=new CornerRadius(11) },370,7,40,22);
        var knob=At(line,new Border { Background=Brushes.White,CornerRadius=new CornerRadius(8) },373,10,16,16);
        bool value=initial;
        void Paint() {
            rail.Background=Ink(value?Accent:"#434651");
            Canvas.SetLeft(knob,value?391:373);
            AutomationProperties.SetName(b,T(key));
            AutomationProperties.SetItemStatus(b,value?"On":"Off");
        }
        b.Click+=(_,_)=>{ value=!value; save(value); Paint(); }; Paint();
    }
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
        Title="Sacred Equalizer Setup"; WindowStyle=WindowStyle.None; ResizeMode=ResizeMode.CanMinimize;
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
        At(hero,new Spectrum(),3,273,262,178);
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
    void Browse()
    {
        using var dialog=new Forms.FolderBrowserDialog { Description=T("folder"),SelectedPath=Directory.Exists(folder)?folder:Path.GetDirectoryName(folder) };
        if(dialog.ShowDialog()!=Forms.DialogResult.OK) return;
        folder=dialog.SelectedPath;
        if(!string.Equals(Path.GetFileName(folder),Package.App,StringComparison.OrdinalIgnoreCase)) folder=Path.Combine(folder,Package.App);
        ShowScreen(Screen.Options);
    }
    internal void ShowScreen(Screen state,int? locale=null)
    {
        if(locale.HasValue) lang=locale.Value;
        screen=state; panel.Children.Clear();
        language.Content=names[lang]+"  ▾";
        subtitle.Text=T("setup")+"  ·  "+Package.Version.ToString(3);
        close.ToolTip=T("close"); language.IsEnabled=close.IsEnabled=!busy;
        for(int i=0;i<steps.Length;i++) steps[i].Background=Ink(i<=(state==Screen.Error?0:(int)state)?Accent:"#383443");
        if(IsVisible && SystemParameters.ClientAreaAnimation)
            panel.BeginAnimation(OpacityProperty,new DoubleAnimation(.3,1,TimeSpan.FromMilliseconds(175)));
        if(state==Screen.Options) {
            Label(panel,T("title"),0,6,410,24,Light,true);
            Label(panel,T("description"),0,58,410,14,Muted);
            Label(panel,T("folder"),0,146,410,13,Light,true);
            var path=Label(panel,folder,12,187,existing?384:278,12.5);
            path.TextWrapping=TextWrapping.NoWrap; path.TextTrimming=TextTrimming.CharacterEllipsis; path.ToolTip=folder;
            var field=At(panel,new Border { Background=Ink("#191B22"),CornerRadius=new CornerRadius(9),BorderThickness=new Thickness(1),BorderBrush=Ink("#343540") },0,175,existing?410:302,40);
            Panel.SetZIndex(field,-1);
            if(!existing) Btn(panel,T("browse"),312,175,98,Browse);
            Option("desktop",237,desktop,v=>desktop=v);
            Option("startup",280,startup,v=>startup=v);
            Btn(panel,T("cancel"),0,354,134,Close);
            Btn(panel,T(Package.Installed?"repair":"install"),146,354,264,Install,true).IsDefault=true;
        } else if(state==Screen.Done) {
            Label(panel,T("done"),0,6,410,24,Light,true);
            Label(panel,T("ready"),0,57,410,14,Muted);
            At(panel,new Border { CornerRadius=new CornerRadius(13),Background=Ink("#241B27"),BorderBrush=Ink("#4E3249"),BorderThickness=new Thickness(1) },0,121,410,153);
            Label(panel,T("restartTitle"),17,137,376,15,Accent,true);
            Label(panel,T("restart"),17,169,376,13,"#E4D8E3");
            Option("launch",293,launch,v=>launch=v);
            Btn(panel,T("finish"),0,354,410,Finish,true).IsDefault=true;
        } else if(state==Screen.Error) {
            Label(panel,T("error"),0,54,410,24,Light,true);
            Label(panel,strings.ContainsKey(failure??"")?T(failure):T("msiError")+" ("+failure+")",0,125,410,15,Muted);
            Btn(panel,T("close"),0,354,134,Close);
            Btn(panel,T("back"),146,354,264,()=>ShowScreen(Screen.Options),true);
        } else {
            Label(panel,T("installing"),0,93,410,23,Light,true);
            Label(panel,T("prepare"),0,177,410,14,Muted);
            At(panel,new Border { Background=Ink(Surface),CornerRadius=new CornerRadius(4) },0,218,410,7);
            At(panel,new Border { Background=Gradient(Accent,Shade),CornerRadius=new CornerRadius(4),Width=16 },0,218,0,7);
        }
    }
    async void Install()
    {
        if(busy) return;
        ShowScreen(Screen.Installing);
        var status=(TextBlock)panel.Children[1];
        var bar=(Border)panel.Children[3];
        var progress=new Progress<int>(phase=>{
            status.Text=T(phase==1?"prepare":phase==2?"copy":"verify");
            bar.BeginAnimation(WidthProperty,new DoubleAnimation(phase==1?90:phase==2?278:410,TimeSpan.FromMilliseconds(230)));
        });
        try {
            int code=await Task.Run(()=>Package.Install(folder,desktop,startup,progress));
            if(code==0 || code==3010) { ShowScreen(Screen.Done); return; }
            failure=code==1618?"busy":code==1638?"newer":code.ToString();
        } catch(Exception ex) { failure=strings.ContainsKey(ex.Message)?ex.Message:ex.HResult.ToString("X8"); }
        ShowScreen(Screen.Error);
    }
    void Finish()
    {
        if(launch) {
            try { Process.Start(new ProcessStartInfo(Path.Combine(folder,Package.FileName)){ UseShellExecute=false,WorkingDirectory=folder }); }
            catch(Exception ex) { MessageBox.Show(this,ex.Message,Package.App); return; }
        }
        Close();
    }
    internal FrameworkElement Preview=>root;
}

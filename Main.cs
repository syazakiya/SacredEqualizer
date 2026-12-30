using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shell;
using System.Windows.Threading;
using Microsoft.Win32;
using static SacredEqualizer.Art;

[assembly: AssemblyTitle("Sacred Equalizer")]
[assembly: AssemblyProduct("Sacred Equalizer")]
[assembly: AssemblyVersion("2.0.0.0")]
[assembly: AssemblyFileVersion("2.0.0.0")]

namespace SacredEqualizer;

internal static class Program
{
    // Load the audio library from this executable. No extracted DLLs or installer.
    internal static void RegisterAudio()
    {
        AppDomain.CurrentDomain.AssemblyResolve+=(_,e)=>{
            if(new AssemblyName(e.Name).Name!="NAudio") return null;
            using var stream=Assembly.GetExecutingAssembly().GetManifestResourceStream("NAudio.dll");
            using var bytes=new MemoryStream(); stream.CopyTo(bytes);
            return Assembly.Load(bytes.ToArray());
        };
    }
    [STAThread]
    static void Main()
    {
        RegisterAudio();
        using var single=new Mutex(true,@"Local\SacredEqualizer.Player",out bool first);
        if(!first) { MessageBox.Show("Sacred Equalizer уже открыт.","Sacred Equalizer"); return; }
        var app=new Application();
        app.Run(new Studio());
    }
}

internal sealed class Studio : Window
{
    const string Light="#EFF1F6", Muted="#A1A9BA", Tile="#22252D", Base="#0A0B0E", Clear="#00000000";
    readonly Settings settings=new();
    Mix Mix=>settings.Current;
    readonly Player player=new();
    readonly Fader bass=new("Бас",true,true), master=new("Общее усиление",true);
    readonly Analyzer analyzer=new();
    readonly Fader[] bands=new Fader[10];
    readonly Button[] tones=new Button[Mix.Names.Length];
    readonly Button[] colors=new Button[Themes.Length], speeds=new Button[3];
    readonly Canvas page=new() { Width=1080,Height=628,Background=Ink(Base),ClipToBounds=true };
    readonly Canvas surface=new(), drawer=new() { Background=Ink("#16181E") };
    readonly DispatcherTimer clock=new() { Interval=TimeSpan.FromMilliseconds(125) };
    readonly DispatcherTimer save=new() { Interval=TimeSpan.FromMilliseconds(550) };
    readonly TextBlock track,time,gain,caption;
    readonly Button gear,play,power,protect,favorite,display;
    readonly Border shade,progress,seek;
    readonly TranslateTransform slide=new();
    readonly bool preview;
    string[] files=Array.Empty<string>();
    int index;
    bool confirmed,open;
    const string Formats="*.mp3;*.wav;*.flac;*.m4a;*.aac;*.wma;*.aif;*.aiff";

    static T Place<T>(Canvas host,T el,double x,double y,double w=0,double h=0) where T:FrameworkElement
    {
        if(w>0) el.Width=w;
        if(h>0) el.Height=h;
        Canvas.SetLeft(el,x); Canvas.SetTop(el,y); host.Children.Add(el); return el;
    }
    static TextBlock Text(Canvas host,string text,double x,double y,double size=13,string color=Light,bool bold=false) =>
        Place(host,new TextBlock { Text=text,FontSize=size,Foreground=Ink(color),FontWeight=bold?FontWeights.SemiBold:FontWeights.Normal },x,y);
    static ControlTemplate ButtonTemplate()
    {
        var border=new FrameworkElementFactory(typeof(Border));
        border.SetValue(Border.CornerRadiusProperty,new CornerRadius(7));
        border.SetValue(Border.BackgroundProperty,new TemplateBindingExtension(BackgroundProperty));
        var content=new FrameworkElementFactory(typeof(ContentPresenter));
        content.SetValue(HorizontalAlignmentProperty,HorizontalAlignment.Center);
        content.SetValue(VerticalAlignmentProperty,VerticalAlignment.Center);
        border.AppendChild(content);
        return new ControlTemplate(typeof(Button)) { VisualTree=border };
    }
    static readonly ControlTemplate Rounded=ButtonTemplate();
    static DoubleAnimation Tween(double to,int ms)=>new(to,TimeSpan.FromMilliseconds(ms)) { EasingFunction=new CubicEase { EasingMode=EasingMode.EaseOut } };
    static Button Btn(Canvas host,string title,double x,double y,double w,Action action,string bg=Tile,string fg=Light,double h=34)
    {
        var scale=new ScaleTransform();
        var b=Place(host,new Button { Content=title,Template=Rounded,Foreground=Ink(fg),Background=Ink(bg),
            FontWeight=FontWeights.SemiBold,FontSize=13,Cursor=Cursors.Hand,RenderTransformOrigin=new Point(.5,.5),RenderTransform=scale },x,y,w,h);
        void Zoom(double target) {
            scale.BeginAnimation(ScaleTransform.ScaleXProperty,Tween(target,130));
            scale.BeginAnimation(ScaleTransform.ScaleYProperty,Tween(target,130));
        }
        b.MouseEnter+=(_,_)=>Zoom(1.055); b.MouseLeave+=(_,_)=>Zoom(1);
        b.PreviewMouseLeftButtonDown+=(_,_)=>Zoom(.94); b.PreviewMouseLeftButtonUp+=(_,_)=>Zoom(1);
        b.Click+=(_,_)=>action(); return b;
    }
    static Button IconButton(Canvas host,string icon,string tip,double x,double y,Action click,bool main=false)
    {
        var b=Btn(host,icon,x,y,40,click,main?Accent:Clear,main?Base:Light,40);
        b.FontFamily=new FontFamily("Segoe MDL2 Assets"); b.FontSize=main?19:16;
        b.ToolTip=tip; AutomationProperties.SetName(b,tip); return b;
    }
    static void Highlight(Button b,bool on)
    {
        b.Foreground=Ink(on?Base:Light); b.Background=Ink(on?Accent:Tile);
    }
    public Studio(bool preview=false)
    {
        this.preview=preview;
        Title="Sacred Equalizer"; FontFamily=new FontFamily("Segoe UI"); Background=page.Background;
        WindowStyle=WindowStyle.None; ResizeMode=ResizeMode.CanMinimize;
        WindowChrome.SetWindowChrome(this,new WindowChrome { CaptionHeight=0,ResizeBorderThickness=new Thickness(0),GlassFrameThickness=new Thickness(0),UseAeroCaptionButtons=false });
        WindowStartupLocation=WindowStartupLocation.CenterScreen;
        var work=SystemParameters.WorkArea;
        double scale=Math.Min(1,Math.Min((work.Height-24)/page.Height,(work.Width-24)/page.Width));
        Width=page.Width*scale; Height=page.Height*scale;
        Content=new Viewbox { Child=page };
        Place(page,surface,0,0,page.Width,page.Height);
        var bar=Place(surface,new Border { Background=Brushes.Transparent },0,0,1080,47);
        bar.MouseLeftButtonDown+=(_,e)=>{ if(e.LeftButton==MouseButtonState.Pressed) DragMove(); };
        Place(surface,new Mark { IsHitTestVisible=false },21,13,22,22);
        Text(surface,Title,52,12,15,Light,true).IsHitTestVisible=false;
        gear=IconButton(surface,"\uE713","Настройки",938,4,()=>ShowDrawer(true));
        IconButton(surface,"\uE921","Свернуть",991,4,()=>WindowState=WindowState.Minimized).FontSize=12;
        IconButton(surface,"\uE8BB","Закрыть",1032,4,Close).FontSize=12;

        var face=new Canvas();
        Place(surface,new Border { Child=face,Background=Gradient("#181A1F","#101115",90),CornerRadius=new CornerRadius(14) },18,52,1044,236);
        Place(face,bass,-7,1); Place(face,master,809,1);
        bass.Adjust+=v=>Edit(m=>m.Bass=v); master.Adjust+=v=>Edit(m=>m.Master=v);
        Place(face,analyzer,222,35,600,164);
        analyzer.Source=()=>player.Levels;
        var panel=new Canvas();
        Place(surface,new Border { Child=panel,Background=Ink("#111318"),CornerRadius=new CornerRadius(14) },18,299,1044,242);
        foreach(int d in new[]{12,0,-12}) {
            Text(panel,Signed(d),18,103-d*6,12,Muted);
            if(d==0) Place(panel,new Border { Background=Ink("#252931") },55,112,905,1);
        }
        string[] labels={"31","63","125","250","500","1 кГц","2 кГц","4 кГц","8 кГц","16 кГц"};
        for(int i=0;i<10;i++) {
            int id=i;
            var f=bands[i]=Place(panel,new Fader(labels[i],index:i),56+i*91,18);
            f.Adjust+=v=>Edit(m=>m.Bands[id]=v);
        }
        Text(panel,"Гц",19,203,12,Muted);
        power=IconButton(panel,"\uE7E8","Включить обработку",985,59,()=>Edit(m=>m.Enabled=!m.Enabled));
        IconButton(panel,"\uE72C","Сбросить уровни",985,122,Reset).Foreground=Ink(Muted);

        IconButton(surface,"\uE892","Предыдущий трек",22,565,()=>Skip(-1));
        play=IconButton(surface,"\uE768","Воспроизвести или приостановить",68,565,Toggle,true);
        IconButton(surface,"\uE893","Следующий трек",114,565,()=>Skip(1));
        track=Text(surface,"Перетащите музыку в окно",177,561,14,Light,true);
        track.Width=530; track.TextTrimming=TextTrimming.CharacterEllipsis;
        time=Text(surface,"0:00 / 0:00",714,563,12,Muted); time.Width=148; time.TextAlignment=TextAlignment.Right;
        var rail=new Grid();
        seek=Place(surface,new Border { Child=rail,Background=Brushes.Transparent,Cursor=Cursors.Hand },177,586,685,20);
        rail.Children.Add(new Border { Height=4,CornerRadius=new CornerRadius(2),Background=Ink("#30333D") });
        progress=new Border { Height=4,Width=0,HorizontalAlignment=HorizontalAlignment.Left,CornerRadius=new CornerRadius(2),Background=Gradient(Accent,"#BD91FF") };
        rail.Children.Add(progress);
        seek.MouseLeftButtonDown+=(_,e)=>{ if(player.Loaded) { seek.CaptureMouse(); Scrub(e); } };
        seek.MouseMove+=(_,e)=>{ if(seek.IsMouseCaptured) Scrub(e); };
        seek.MouseLeftButtonUp+=(_,_)=>seek.ReleaseMouseCapture();
        Btn(surface,"Открыть музыку",895,566,162,Pick,Tile,Light,38);

        shade=Place(page,new Border { Background=Ink("#88000000"),Visibility=Visibility.Collapsed },0,0,page.Width,page.Height);
        shade.MouseLeftButtonDown+=(_,_)=>ShowDrawer(false);
        Place(page,drawer,710,0,370,page.Height);
        drawer.Visibility=Visibility.Collapsed; drawer.RenderTransform=slide;
        Text(drawer,"Настройки",24,23,21,Light,true);
        var back=IconButton(drawer,"\uE8BB","Закрыть настройки",312,17,()=>ShowDrawer(false));
        back.FontSize=13;
        Text(drawer,"Пресеты",24,78,14,Muted,true);
        for(int i=0;i<tones.Length;i++) {
            int id=i;
            tones[i]=Btn(drawer,Mix.Names[i],24+i%3*110,109+i/3*43,102,()=>Edit(m=>m.Tone(id),true));
        }
        favorite=Btn(drawer,"Мой звук",24,203,156,Recall);
        Btn(drawer,"Сохранить",190,203,156,Favorite);
        Text(drawer,"Звук и отображение",24,264,14,Muted,true);
        protect=Btn(drawer,"",24,295,322,()=>Edit(m=>m.Auto=!m.Auto));
        display=Btn(drawer,"",24,338,322,()=>{ settings.Live=!settings.Live; analyzer.SetLive(settings.Live); RenderMix(); ScheduleSave(); });
        gain=Text(drawer,"",24,243,12,Muted);
        caption=Text(drawer,"",24,56,12,Muted);
        Text(drawer,"Скорость регуляторов",24,398,13,Muted,true);
        string[] names={"Медленно","Средне","Быстро"};
        for(int i=0;i<3;i++) {
            int id=i;
            speeds[i]=Btn(drawer,names[i],24+110*i,425,102,()=>{ settings.Speed=id; StyleControls(); ScheduleSave(); },h:30);
        }
        Text(drawer,"Основной цвет",24,477,13,Muted,true);
        string[] shades={"Бирюза","Голубой","Сиреневый","Розовый","Персиковый","Золотой","Белый"};
        for(int i=0;i<colors.Length;i++) {
            int id=i;
            var swatch=colors[i]=Btn(drawer,"",24+47*i,506,39,()=>{ settings.Theme=id; StyleControls(); ScheduleSave(); },Themes[i],Base,26);
            swatch.ToolTip=shades[i]; AutomationProperties.SetName(swatch,shades[i]);
        }
        Text(drawer,"Shift + мышь для точной настройки.\nДвойной щелчок сбрасывает уровень.",24,560,13,Muted);
        PreviewKeyDown+=(_,e)=>{
            if(e.Key==Key.Escape && open) { ShowDrawer(false); e.Handled=true; }
            else if(!open && e.Key==Key.Space) { Toggle(); e.Handled=true; }
            else if(!open && e.Key==Key.O && Keyboard.Modifiers==ModifierKeys.Control) { Pick(); e.Handled=true; }
        };
        AllowDrop=true;
        Drop+=(_,e)=>{ if(!open && e.Data.GetData(DataFormats.FileDrop) is string[] paths) Queue(paths); };
        player.Ended+=error=>Dispatcher.BeginInvoke(new Action(()=>{
            if(!IsVisible || player.Playing) return;
            if(error!=null) Error(error);
            else if(index+1<files.Length) LoadTrack(index+1);
            else player.Seek(0);
            Transport();
        }));
        clock.Tick+=(_,_)=>Transport(); save.Tick+=(_,_)=>Save();
        if(!preview) {
            try { settings.Load(); } catch(Exception ex) { Loaded+=(_,_)=>Error(ex); }
            Loaded+=(_,_)=>{ analyzer.Listen(true); clock.Start(); };
            StateChanged+=(_,_)=>analyzer.Listen(WindowState!=WindowState.Minimized);
            Closing+=(_,_)=>{ if(save.IsEnabled) Save(); };
            Closed+=(_,_)=>{ clock.Stop(); analyzer.Listen(false); player.Dispose(); };
        }
        if(!settings.Live) analyzer.SetLive(false);
        StyleControls();
    }
    void StyleControls()
    {
        Accent=Themes[settings.Theme];
        for(int i=0;i<colors.Length;i++) colors[i].Content=i==settings.Theme?"✓":"";
        for(int i=0;i<3;i++) Highlight(speeds[i],i==settings.Speed);
        bass.Speed=master.Speed=settings.Speed;
        play.Background=Ink(Accent); progress.Background=Gradient(Accent,Shade);
        surface.Children.OfType<Mark>().Single().InvalidateVisual();
        bass.InvalidateVisual(); master.InvalidateVisual();
        foreach(var band in bands) band.InvalidateVisual();
        analyzer.Recolor(); RenderMix();
    }
    internal FrameworkElement Preview=>page;
    internal void ShowDrawer(bool show)
    {
        if(open==show) return;
        open=show; surface.IsEnabled=!show;
        if(show) { shade.Visibility=drawer.Visibility=Visibility.Visible; drawer.Children.OfType<Button>().First().Focus(); }
        else gear.Focus();
        void Finish() { if(!open) shade.Visibility=drawer.Visibility=Visibility.Collapsed; }
        if(preview || !SystemParameters.ClientAreaAnimation) { Finish(); return; }
        var animation=Tween(show?0:drawer.Width,190);
        if(show) animation.From=drawer.Width;
        animation.Completed+=(_,_)=>Finish();
        slide.BeginAnimation(TranslateTransform.XProperty,animation);
        var fade=Tween(show?1:0,175); if(show) fade.From=0;
        shade.BeginAnimation(OpacityProperty,fade);
    }
    void RenderMix(bool animate=false)
    {
        bass.SetLevel(Mix.Bass,animate); master.SetLevel(Mix.Master,animate);
        for(int i=0;i<bands.Length;i++) bands[i].SetLevel(Mix.Bands[i],animate);
        analyzer.Set(Mix); player.Apply(Mix);
        for(int i=0;i<tones.Length;i++) Highlight(tones[i],Mix.Matches(i));
        favorite.Opacity=settings.Favorite==null?.55:1;
        power.ToolTip=Mix.Enabled?"Выключить обработку":"Включить обработку";
        AutomationProperties.SetName(power,(string)power.ToolTip);
        power.Foreground=Ink(Mix.Enabled?Accent:Muted);
        protect.Content="Автокомпенсация: "+(Mix.Auto?"вкл.":"выкл.");
        display.Content=analyzer.Live?"Анализатор: спектр музыки":"Анализатор: настройки EQ";
        gain.Text=Mix.Enabled?"Предусиление: "+Signed(Mix.Preamp)+" дБ":"Обработка отключена";
        caption.Text=Mix.Risk?"Высокое усиление — убавьте громкость":"Ограничитель пиков включён";
        caption.Foreground=Ink(Mix.Risk?"#FFB077":Muted);
    }
    bool Ask(string message)=>MessageBox.Show(this,message,Title,MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)==MessageBoxResult.Yes;
    bool Approve(Mix mix)
    {
        if(confirmed||!mix.Enabled||(!mix.Risk && mix.Master<=0 && mix.Auto)) return true;
        Mouse.Capture(null);
        return confirmed=Ask("Усиление может резко увеличить громкость музыки. Убавьте громкость колонок. Разрешить усиление на этот сеанс?");
    }
    void Edit(Action<Mix> change,bool animate=false)
    {
        var next=Mix.Copy(); change(next);
        if(!Approve(next)) return;
        settings.Current=next; RenderMix(animate);
        ScheduleSave();
    }
    void ScheduleSave() { save.Stop(); if(!preview) save.Start(); }
    void Save()
    {
        save.Stop();
        try { settings.Save(settings.Snapshot()); } catch(Exception e) { Error(e); }
    }
    void Reset()
    {
        if(Ask("Сбросить уровни и включить автокомпенсацию? Громкость может измениться."))
            Edit(m=>{ m.Tone(0); m.Master=0; m.Auto=true; },true);
    }
    void Favorite()
    {
        if(settings.Favorite!=null && !Ask("Заменить профиль «Мой звук»?")) return;
        settings.Favorite=Mix.Copy(); Save(); RenderMix();
        favorite.BeginAnimation(OpacityProperty,new DoubleAnimation(.25,1,TimeSpan.FromMilliseconds(350)) { FillBehavior=FillBehavior.Stop });
    }
    void Recall()
    {
        var f=settings.Favorite;
        if(f==null) { MessageBox.Show(this,"Настройте звук и нажмите «Сохранить».",Title); return; }
        Edit(m=>{ m.Bass=f.Bass;m.Master=f.Master;m.Auto=f.Auto;m.Enabled=f.Enabled;m.Bands=(int[])f.Bands.Clone(); },true);
    }
    void Error(Exception ex) { Mouse.Capture(null); MessageBox.Show(this,ex.Message,Title,MessageBoxButton.OK,MessageBoxImage.Warning); }
    void Pick()
    {
        var dialog=new OpenFileDialog { Title="Открыть музыку",Filter="Музыка|"+Formats,Multiselect=true };
        if(dialog.ShowDialog(this)==true) Queue(dialog.FileNames);
    }
    void Queue(string[] paths)
    {
        var accepted=paths.Where(p=>Formats.Split(';').Contains("*"+Path.GetExtension(p),StringComparer.OrdinalIgnoreCase)).ToArray();
        if(accepted.Length==0) { MessageBox.Show(this,"Выберите музыкальные файлы, например MP3, FLAC или WAV.",Title); return; }
        if(!Approve(Mix)) return;
        files=accepted; LoadTrack(0);
    }
    void LoadTrack(int i)
    {
        index=i;
        try {
            player.Open(files[i],Mix);
            track.Text=(files.Length>1?$"{i+1}/{files.Length}    ":"")+Path.GetFileNameWithoutExtension(files[i]);
            player.Toggle();
        } catch(Exception ex) { player.Dispose(); track.Text="Не удалось открыть трек"; Error(ex); }
        Transport();
    }
    void Skip(int delta)
    {
        if(files.Length==0) { Pick(); return; }
        if(Approve(Mix)) LoadTrack((index+delta+files.Length)%files.Length);
    }
    void Toggle()
    {
        if(!player.Loaded) { Pick(); return; }
        if(!player.Playing && !Approve(Mix)) return;
        try { player.Toggle(); Transport(); } catch(Exception ex) { Error(ex); }
    }
    void Scrub(MouseEventArgs e)
    {
        try { player.Seek(e.GetPosition(seek).X/seek.Width*player.Duration); Transport(); } catch(Exception ex) { Error(ex); }
    }
    static string Stamp(double s)=>$"{(int)s/60}:{(int)s%60:00}";
    void Transport()
    {
        play.Content=player.Playing?"\uE769":"\uE768";
        double pos=player.Position,len=player.Duration;
        time.Text=Stamp(pos)+" / "+Stamp(len);
        progress.Width=len>0?Math.Min(seek.Width,seek.Width*pos/len):0;
    }
}

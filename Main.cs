using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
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
[assembly: AssemblyVersion("2.1.2.0")]
[assembly: AssemblyFileVersion("2.1.2.0")]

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
        using var legacy=new Mutex(true,@"Local\SacredEqualizer.v1",out bool free);
        if(!free) { MessageBox.Show("Закройте прежнюю версию Sacred Equalizer.","Sacred Equalizer"); return; }
        using var single=new Mutex(true,@"Local\SacredEqualizer.Player",out bool first);
        if(!first) { MessageBox.Show("Sacred Equalizer уже открыт.","Sacred Equalizer"); return; }
        var app=new Application();
        app.Run(new Studio());
    }
}

internal sealed class Studio : Window
{
    const string Light="#EFF1F6", Muted="#A1A9BA", Tile="#22252D", Base="#0A0B0E", Clear="#00000000";
    readonly Settings settings;
    Mix Mix=>settings.Current;
    readonly Player player=new();
    readonly MediaRemote remote=new();
    MediaRemote.Info media;
    OutputMeter meter;
    LinkedProfile linked;
    readonly Mix passthrough=new() { Enabled=false };
    readonly DispatcherTimer apply=new() { Interval=TimeSpan.FromMilliseconds(100) };
    Task write=Task.CompletedTask;
    bool reading,closed,changed;
    DateTime nextScan;
    readonly Border cover;
    readonly TextBlock artist;
    readonly Button prev,next,source;
    bool External=>media!=null && !player.Loaded;
    readonly Fader bass=new("Бас",true,true), master=new("Общее усиление",true);
    readonly Analyzer analyzer=new();
    readonly Fader[] bands=new Fader[10];
    readonly Button[] tones=new Button[Mix.Names.Length];
    readonly Button[] colors=new Button[Themes.Length], speeds=new Button[3];
    readonly Canvas page=new() { Width=1080,Height=628,Background=Ink(Base),ClipToBounds=true };
    readonly Canvas surface=new(), drawer=new() { Background=Ink("#16181E") }, presets=new() { Background=Ink("#16181E") };
    readonly Button presetButton;
    readonly TextBlock[] checks=new TextBlock[Mix.Names.Length];
    readonly TextBlock savedCheck;
    Canvas activeDrawer;
    readonly DispatcherTimer clock=new() { Interval=TimeSpan.FromMilliseconds(125) };
    readonly DispatcherTimer save=new() { Interval=TimeSpan.FromMilliseconds(550) };
    readonly DispatcherTimer feedback=new() { Interval=TimeSpan.FromSeconds(2.5) };
    readonly Button savePreset;
    bool confirmReplacement;
    readonly TextBlock track,time,gain,caption;
    readonly Button gear,play,power,protect,favorite,display;
    readonly Border shade,progress,seek;
    readonly Border dialPanel,bandPanel;
    bool? displayedPower;
    readonly TranslateTransform slide=new();
    readonly bool preview;
    string[] files=Array.Empty<string>();
    int index;
    bool open;
    enum VolumeChoice { Unasked, Allowed, Declined }
    VolumeChoice volumeChoice;
    readonly Button allowVolume,warningToggle;
    Border prompt;
    Action cancelPrompt;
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
    public Studio(bool preview=false,Settings store=null)
    {
        settings=store??new Settings();
        this.preview=preview;
        Title="Sacred Equalizer 2.1.2"; FontFamily=new FontFamily("Segoe UI"); Background=page.Background;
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
        Text(surface,"Sacred Equalizer",52,12,15,Light,true).IsHitTestVisible=false;
        Text(surface,"2.1.2",177,15,11,Muted).IsHitTestVisible=false;
        presetButton=Btn(surface,"Пресеты",818,9,110,()=>ShowDrawer(true,true),Tile,Light,30);
        AutomationProperties.SetName(presetButton,"Пресеты");
        gear=IconButton(surface,"\uE713","Настройки",938,4,()=>ShowDrawer(true));
        IconButton(surface,"\uE921","Свернуть",991,4,()=>WindowState=WindowState.Minimized).FontSize=12;
        IconButton(surface,"\uE8BB","Закрыть",1032,4,Close).FontSize=12;

        var face=new Canvas();
        dialPanel=Place(surface,new Border { Child=face,Background=Gradient("#181A1F","#101115",90),CornerRadius=new CornerRadius(14) },18,52,1044,236);
        Place(face,bass,-7,1); Place(face,master,809,1);
        bass.Adjust+=v=>Edit(m=>m.Bass=v); master.Adjust+=v=>Edit(m=>m.Master=v);
        Place(face,analyzer,222,35,600,164);
        analyzer.Source=()=>player.Loaded?player.Levels:meter?.Levels;
        var panel=new Canvas();
        bandPanel=Place(surface,new Border { Child=panel,Background=Ink("#111318"),CornerRadius=new CornerRadius(14) },18,299,1044,242);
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
        power=IconButton(surface,"\uE7E8","Включить обработку",Canvas.GetLeft(bandPanel)+985,Canvas.GetTop(bandPanel)+59,()=>Edit(m=>m.Enabled=!m.Enabled));
        IconButton(panel,"\uE72C","Сбросить уровни",985,122,Reset).Foreground=Ink(Muted);

        prev=IconButton(surface,"\uE892","Предыдущий трек",22,565,()=>Skip(-1));
        play=IconButton(surface,"\uE768","Воспроизвести или приостановить",68,565,Toggle,true);
        next=IconButton(surface,"\uE893","Следующий трек",114,565,()=>Skip(1));
        cover=Place(surface,new Border { Background=Ink(Tile),CornerRadius=new CornerRadius(6),Child=new Mark { Margin=new Thickness(9) } },174,559,50,50);
        track=Text(surface,"Включите музыку",238,561,14,Light,true);
        artist=Text(surface,"Или выберите файл",238,585,12,Muted);
        foreach(var line in new[]{track,artist}) { line.Width=291; line.TextTrimming=TextTrimming.CharacterEllipsis; }
        time=Text(surface,"0:00 / 0:00",540,561,12,Muted); time.Width=145;
        source=Btn(surface,"К медиапанели",861,555,135,()=>{ if(player.Loaded) { player.Dispose(); files=Array.Empty<string>(); Transport(); UpdateMeter(); } },Clear,Muted,28);
        var rail=new Grid();
        seek=Place(surface,new Border { Child=rail,Background=Brushes.Transparent,Cursor=Cursors.Hand },540,586,445,20);
        rail.Children.Add(new Border { Height=4,CornerRadius=new CornerRadius(2),Background=Ink("#30333D") });
        progress=new Border { Height=4,Width=0,HorizontalAlignment=HorizontalAlignment.Left,CornerRadius=new CornerRadius(2),Background=Gradient(Accent,"#BD91FF") };
        rail.Children.Add(progress);
        seek.MouseLeftButtonDown+=(_,e)=>{ if(player.Loaded || (External && media.CanSeek)) { seek.CaptureMouse(); Scrub(e); } };
        seek.MouseMove+=(_,e)=>{ if(seek.IsMouseCaptured) Scrub(e); };
        seek.MouseLeftButtonUp+=(_,e)=>{
            if(seek.IsMouseCaptured && External && media.CanSeek) Send(0,Math.Max(0,Math.Min(1,e.GetPosition(seek).X/seek.Width))*media.Length);
            seek.ReleaseMouseCapture();
        };
        IconButton(surface,"\uE8E5","Открыть музыку (Ctrl+O)",1012,565,Pick);

        shade=Place(page,new Border { Background=Ink("#88000000"),Visibility=Visibility.Collapsed },0,0,page.Width,page.Height);
        shade.MouseLeftButtonDown+=(_,_)=>ShowDrawer(false);
        foreach(var panelMenu in new[]{presets,drawer}) {
            Place(page,panelMenu,710,0,370,page.Height);
            panelMenu.Visibility=Visibility.Collapsed; panelMenu.RenderTransform=slide;
            string title=panelMenu==presets?"Пресеты":"Настройки";
            Text(panelMenu,title,24,23,21,Light,true);
            IconButton(panelMenu,"\uE8BB","Закрыть: "+title,312,17,()=>ShowDrawer(false)).FontSize=13;
        }
        activeDrawer=drawer;
        Text(presets,"Готовые профили",24,73,13,Muted,true);
        for(int i=0;i<tones.Length;i++) {
            int id=i;
            int y=103+i*54;
            tones[i]=Btn(presets,Mix.Names[i],24,y,322,()=>Edit(m=>m.Tone(id),true),h:45);
            var tone=new Mix(); tone.Tone(i);
            for(int j=0;j<10;j++) {
                double height=4+(tone.GainAtBand(j)+4)*.96;
                Place(presets,new Border { Background=Ink(Muted),CornerRadius=new CornerRadius(1.5),IsHitTestVisible=false },41+j*5,y+32-height,3,height);
            }
            checks[i]=Text(presets,"✓",309,y+10,17,Accent,true);
            checks[i].IsHitTestVisible=false;
        }
        Text(presets,"Личный профиль",24,450,13,Muted,true);
        favorite=Btn(presets,"Мой звук",24,480,322,Recall,h:44);
        savedCheck=Text(presets,"✓",309,490,17,Accent,true);
        savedCheck.IsHitTestVisible=false;
        savePreset=Btn(presets,"Сохранить",24,539,322,Favorite,h:38);
        Text(presets,"Сохранить текущие уровни в «Мой звук»",24,585,12,Muted);
        savePreset.ToolTip="Сохранить текущие уровни в «Мой звук»";
        feedback.Tick+=(_,_)=>ClearFeedback();
        Closed+=(_,_)=>feedback.Stop();
        Text(drawer,"Звук и отображение",24,124,14,Muted,true);
        protect=Btn(drawer,"",24,155,322,()=>Edit(m=>m.Auto=!m.Auto));
        display=Btn(drawer,"",24,199,322,()=>{
            if(!settings.Live) { settings.Live=true; settings.Dots=false; }
            else if(!settings.Dots) settings.Dots=true;
            else settings.Live=false;
            analyzer.SetLive(settings.Live); analyzer.SetDots(settings.Dots); UpdateMeter(); RenderMix(); ScheduleSave();
        });
        display.ToolTip="Переключить: неон, точки, график настроек";
        gain=Text(drawer,"",24,79,12,Muted);
        caption=Text(drawer,"",24,56,12,Muted);
        Text(drawer,"Скорость регуляторов",24,262,13,Muted,true);
        string[] names={"Медленно","Средне","Быстро"};
        for(int i=0;i<3;i++) {
            int id=i;
            speeds[i]=Btn(drawer,names[i],24+110*i,291,102,()=>{ settings.Speed=id; StyleControls(); ScheduleSave(); },h:32);
        }
        Text(drawer,"Shift + мышь для точной настройки.\nДвойной щелчок сбрасывает уровень.",24,337,12,Muted);
        Text(drawer,"Основной цвет",24,398,13,Muted,true);
        string[] shades={"Бирюза","Голубой","Сиреневый","Розовый","Персиковый","Золотой","Белый"};
        for(int i=0;i<colors.Length;i++) {
            int id=i;
            var swatch=colors[i]=Btn(drawer,"",24+47*i,427,39,()=>{ settings.Theme=id; StyleControls(); ScheduleSave(); },Themes[i],Base,26);
            swatch.ToolTip=shades[i]; AutomationProperties.SetName(swatch,shades[i]);
        }
        warningToggle=Btn(drawer,"",24,490,322,ToggleWarnings,h:36);
        warningToggle.ToolTip="Выбор сохранится после перезапуска. При отключении изменения громкости применяются сразу.";
        allowVolume=Btn(drawer,"Разрешить усиление до выхода",24,540,322,()=>{
            volumeChoice=VolumeChoice.Allowed;
            allowVolume.Visibility=Visibility.Collapsed;
        },Accent,Base,32);
        allowVolume.Visibility=Visibility.Collapsed;
        PreviewKeyDown+=(_,e)=>{
            if(prompt!=null) {
                if(e.Key==Key.Escape) { cancelPrompt(); e.Handled=true; }
                else if(e.Key==Key.O && Keyboard.Modifiers==ModifierKeys.Control) e.Handled=true;
                return;
            }
            if(e.Key==Key.Escape && open) { ShowDrawer(false); e.Handled=true; }
            else if(!open && e.Key==Key.Space) { Toggle(); e.Handled=true; }
            else if(!open && e.Key==Key.O && Keyboard.Modifiers==ModifierKeys.Control) { Pick(); e.Handled=true; }
        };
        AllowDrop=true;
        Drop+=(_,e)=>{ if(!open && prompt==null && e.Data.GetData(DataFormats.FileDrop) is string[] paths) Queue(paths); };
        player.Ended+=error=>Dispatcher.BeginInvoke(new Action(()=>{
            if(!IsVisible || player.Playing) return;
            if(error!=null) Error(error);
            else if(index+1<files.Length) LoadTrack(index+1);
            else player.Seek(0);
            Transport();
        }));
        clock.Tick+=(_,_)=>{ Transport(); if(!reading && DateTime.UtcNow>=nextScan) ScanMedia(); };
        save.Tick+=(_,_)=>Save(); apply.Tick+=(_,_)=>ApplySystem();
        if(!preview) {
            try { settings.Load(); } catch(Exception ex) { Loaded+=(_,_)=>Error(ex); }
            try {
                linked=LinkedProfile.Detect();
                if(linked!=null) settings.Current=linked.Current;
            } catch(Exception ex) { Loaded+=(_,_)=>Error(ex); }
            Loaded+=(_,_)=>{ analyzer.Listen(true); clock.Start(); ScanMedia(); UpdateMeter(); };
            StateChanged+=(_,_)=>{ analyzer.Listen(WindowState!=WindowState.Minimized); UpdateMeter(); };
            Closing+=(_,_)=>{
                closed=true; apply.Stop();
                try { write.GetAwaiter().GetResult(); if(changed) linked?.Apply(Mix); } catch(Exception ex) { Error(ex); }
                if(save.IsEnabled) Save();
            };
            Closed+=(_,_)=>{ clock.Stop(); analyzer.Listen(false); meter?.Dispose(); player.Dispose(); };
        }
        if(!settings.Live) analyzer.SetLive(false);
        StyleControls(); Transport();
    }
    void UpdateMeter()
    {
        if(!preview && !closed && !player.Loaded && settings.Live && WindowState!=WindowState.Minimized) meter??=new OutputMeter();
        else { meter?.Dispose(); meter=null; }
    }
    async void ScanMedia()
    {
        if(reading || closed) return;
        reading=true;
        try {
            var info=await Task.Run(remote.Read);
            if(closed) return;
            media=info;
            Transport();
        } finally { reading=false; nextScan=DateTime.UtcNow.AddMilliseconds(850); }
    }
    async void Send(int delta,double? seconds=null)
    {
        if(!await remote.Command(delta,seconds)) { nextScan=DateTime.MinValue; return; }
        if(!closed) ScanMedia();
    }
    async void ApplySystem()
    {
        if(!write.IsCompleted || closed) return;
        apply.Stop(); changed=false;
        var snapshot=Mix;
        try { await (write=Task.Run(()=>linked.Apply(snapshot))); }
        catch(Exception ex) {
            if(closed) return;
            apply.Stop(); changed=false; write=Task.CompletedTask;
            settings.Current=linked.Current; RenderMix(); Error(ex);
        }
    }
    void StyleControls()
    {
        Accent=Themes[settings.Theme];
        allowVolume.Background=Ink(Accent);
        for(int i=0;i<colors.Length;i++) colors[i].Content=i==settings.Theme?"✓":"";
        for(int i=0;i<3;i++) Highlight(speeds[i],i==settings.Speed);
        bass.Speed=master.Speed=settings.Speed;
        play.Background=Ink(Accent); progress.Background=Gradient(Accent,Shade);
        surface.Children.OfType<Mark>().Single().InvalidateVisual();
        bass.InvalidateVisual(); master.InvalidateVisual();
        foreach(var band in bands) band.InvalidateVisual();
        analyzer.SetDots(settings.Dots); RenderMix();
    }
    internal FrameworkElement Preview=>page;
    internal void ShowDrawer(bool show,bool showPresets=false)
    {
        var target=showPresets?presets:drawer;
        if(open==show && (!show || target==activeDrawer)) return;
        ClearFeedback();
        open=show; surface.IsEnabled=!show;
        if(show) {
            activeDrawer.Visibility=Visibility.Collapsed;
            activeDrawer=target;
            shade.Visibility=activeDrawer.Visibility=Visibility.Visible;
            activeDrawer.Children.OfType<Button>().First().Focus();
        } else (activeDrawer==presets?presetButton:gear).Focus();
        void Finish() { if(!open) shade.Visibility=activeDrawer.Visibility=Visibility.Collapsed; }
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
        if(displayedPower!=Mix.Enabled) {
            double opacity=Mix.Enabled?1:.40;
            foreach(var section in new[]{dialPanel,bandPanel}) {
                if(displayedPower.HasValue && !preview && SystemParameters.ClientAreaAnimation)
                    section.BeginAnimation(OpacityProperty,Tween(opacity,180));
                else {
                    section.BeginAnimation(OpacityProperty,null);
                    section.Opacity=opacity;
                }
            }
            displayedPower=Mix.Enabled;
        }
        bass.SetLevel(Mix.Bass,animate); master.SetLevel(Mix.Master,animate);
        for(int i=0;i<bands.Length;i++) bands[i].SetLevel(Mix.Bands[i],animate);
        analyzer.Set(Mix); player.Apply(linked==null?Mix:passthrough);
        MarkPresets();
        power.ToolTip=Mix.Enabled?"Выключить обработку":"Включить обработку";
        AutomationProperties.SetName(power,(string)power.ToolTip);
        power.Foreground=Ink(Mix.Enabled?Accent:Muted);
        protect.Content="Автокомпенсация: "+(Mix.Auto?"вкл.":"выкл.");
        display.Content="Анализатор: "+(!analyzer.Live?"график EQ":settings.Dots?"точки":"неон");
        gain.Text=Mix.Enabled?"Предусиление: "+Signed(Mix.Preamp)+" дБ":"Обработка отключена";
        bool warn=settings.VolumeWarnings && Mix.Risk;
        string mode=linked!=null?"EQ Windows":"EQ плеера";
        caption.Text=mode+" · "+(warn?"Высокое усиление":linked!=null?"профиль Equalizer APO":"только локальные файлы");
        caption.Foreground=Ink(warn?"#FFB077":Muted);
        warningToggle.Content="Предупреждения о громкости: "+(settings.VolumeWarnings?"вкл.":"выкл.");
        warningToggle.Foreground=Ink(settings.VolumeWarnings?Accent:Muted);
    }
    void MarkPresets()
    {
        bool saved=settings.Favorite!=null && Mix.Encode()==settings.Favorite.Encode();
        void MarkRow(Button row,TextBlock check,bool selected) {
            row.Background=Ink(selected?"#25"+Accent.Substring(1):Tile);
            row.Foreground=Ink(selected?Accent:Light);
            check.Foreground=Ink(Accent);
            check.Visibility=selected?Visibility.Visible:Visibility.Collapsed;
        }
        for(int i=0;i<tones.Length;i++) MarkRow(tones[i],checks[i],!saved && Mix.Matches(i));
        MarkRow(favorite,savedCheck,saved);
        favorite.Opacity=settings.Favorite==null?.55:1;
    }
    void ToggleWarnings()
    {
        settings.VolumeWarnings=!settings.VolumeWarnings;
        try { settings.Save(settings.Snapshot()); }
        catch(Exception ex) { settings.VolumeWarnings=!settings.VolumeWarnings; Error(ex); return; }
        save.Stop();
        volumeChoice=VolumeChoice.Unasked;
        allowVolume.Visibility=Visibility.Collapsed;
        RenderMix();
    }
    void Notice(string title,string body,Action accept=null,Action decline=null)
    {
        if(closed) return;
        cancelPrompt?.Invoke();
        Mouse.Capture(null);
        var previous=Keyboard.FocusedElement;
        var card=new Canvas { Width=458,Height=232 };
        var frame=new Border { Background=Ink("#181A20"),BorderBrush=Ink("#373942"),BorderThickness=new Thickness(1),
            CornerRadius=new CornerRadius(18),Width=460,Height=234,Child=card };
        prompt=Place(page,new Border { Background=Ink("#AC040509"),Child=frame },0,0,page.Width,page.Height);
        surface.IsEnabled=activeDrawer.IsEnabled=shade.IsEnabled=false;
        KeyboardNavigation.SetTabNavigation(card,KeyboardNavigationMode.Cycle);
        Place(card,new Mark(),25,24,27,27);
        Text(card,title,65,22,20,Light,true);
        var message=Text(card,body,26,69,14,"#CDD1DE");
        message.Width=406; message.TextWrapping=TextWrapping.Wrap; message.LineHeight=21;
        message.MaxHeight=89; message.TextTrimming=TextTrimming.CharacterEllipsis; message.ToolTip=body;
        void Finish(Action callback) {
            page.Children.Remove(prompt); prompt=null; cancelPrompt=null;
            activeDrawer.IsEnabled=shade.IsEnabled=true; surface.IsEnabled=!open;
            if(previous!=null) Keyboard.Focus(previous);
            callback?.Invoke();
        }
        cancelPrompt=()=>Finish(decline);
        Button cancel=null;
        if(accept!=null) cancel=Btn(card,"Отмена",26,170,139,cancelPrompt,Tile,Light,38);
        var ok=Btn(card,accept==null?"Понятно":"Разрешить до выхода",176,170,256,()=>Finish(accept),Accent,Base,38);
        (cancel??ok).Focus();
        if(!preview && SystemParameters.ClientAreaAnimation)
            prompt.BeginAnimation(OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(135)));
    }
    static bool IsBoost(Mix m)=>m.Enabled && (m.Risk || m.Master>0 || !m.Auto);
    void WithVolumePermission(bool risky,Action action)
    {
        if(!settings.VolumeWarnings || !risky || volumeChoice==VolumeChoice.Allowed) { action(); return; }
        if(volumeChoice==VolumeChoice.Declined) {
            Mouse.Capture(null);
            ShowDrawer(true);
            allowVolume.Focus();
            return;
        }
        Notice("Громкость может вырасти",
            "Сначала убавьте громкость колонок или наушников. Усиление может резко поднять уровень звука.\n\nБольше не спрашивать до закрытия приложения?",
            ()=>{ volumeChoice=VolumeChoice.Allowed; action(); },
            ()=>{ volumeChoice=VolumeChoice.Declined; allowVolume.Visibility=Visibility.Visible; });
    }
    void Edit(Action<Mix> change,bool animate=false)
    {
        var next=Mix.Copy(); change(next);
        int jump=(next.Enabled?next.Preamp:0)-(Mix.Enabled?Mix.Preamp:0);
        bool lowering=next.Enabled && Mix.Enabled && next.Master<Mix.Master && jump<=0;
        WithVolumePermission(jump>=6 || (IsBoost(next) && !lowering),()=>{
            ClearFeedback(); settings.Current=next; RenderMix(animate);
            if(linked!=null && !preview) { changed=true; apply.Start(); }
            ScheduleSave();
        });
    }
    void ScheduleSave() { save.Stop(); if(!preview) save.Start(); }
    void Save()
    {
        save.Stop();
        try { settings.Save(settings.Snapshot()); } catch(Exception e) { Error(e); }
    }
    void Reset()
    {
        Edit(m=>{ m.Tone(0); m.Master=0; m.Auto=true; },true);
    }
    void Favorite()
    {
        feedback.Stop();
        var original=settings.Favorite;
        if(original!=null && original.Encode()!=Mix.Encode() && !confirmReplacement) {
            confirmReplacement=true;
            savePreset.Content="Заменить?";
            savePreset.Foreground=Ink("#FFB077");
            feedback.Start();
            return;
        }
        confirmReplacement=false;
        settings.Favorite=Mix.Copy();
        try { settings.Save(settings.Snapshot()); }
        catch(Exception ex) {
            settings.Favorite=original;
            ClearFeedback(); Error(ex); return;
        }
        save.Stop();
        MarkPresets();
        savePreset.Content="Сохранено";
        savePreset.Foreground=Ink(Accent);
        feedback.Start();
    }
    void ClearFeedback()
    {
        feedback.Stop(); confirmReplacement=false;
        savePreset.Content="Сохранить"; savePreset.Foreground=Ink(Light);
    }
    void Recall()
    {
        var f=settings.Favorite;
        if(f==null) { Notice("Мой звук","Настройте звук и нажмите «Сохранить»."); return; }
        Edit(m=>{ m.Bass=f.Bass;m.Master=f.Master;m.Auto=f.Auto;m.Enabled=f.Enabled;m.Bands=(int[])f.Bands.Clone(); },true);
    }
    void Error(Exception ex) => Notice("Не удалось выполнить действие",ex.Message);
    void Pick()
    {
        var dialog=new OpenFileDialog { Title="Открыть музыку",Filter="Музыка|"+Formats,Multiselect=true };
        if(dialog.ShowDialog(this)==true) Queue(dialog.FileNames);
    }
    void Queue(string[] paths)
    {
        var accepted=paths.Where(p=>Formats.Split(';').Contains("*"+Path.GetExtension(p),StringComparer.OrdinalIgnoreCase)).ToArray();
        if(accepted.Length==0) { Notice("Выберите музыку","Выберите музыкальные файлы, например MP3, FLAC или WAV."); return; }
        WithVolumePermission(IsBoost(Mix),()=>{ files=accepted; LoadTrack(0); });
    }
    void LoadTrack(int i)
    {
        index=i;
        try {
            player.Open(files[i],linked==null?Mix:passthrough);
            track.Text=(files.Length>1?$"{i+1}/{files.Length}    ":"")+Path.GetFileNameWithoutExtension(files[i]);
            player.Toggle();
        } catch(Exception ex) { player.Dispose(); track.Text="Не удалось открыть трек"; Error(ex); }
        Transport(); UpdateMeter();
    }
    void Skip(int delta)
    {
        if(External) { Send(delta); return; }
        if(files.Length==0) { Pick(); return; }
        WithVolumePermission(IsBoost(Mix),()=>LoadTrack((index+delta+files.Length)%files.Length));
    }
    void Toggle()
    {
        if(External) { if(media.CanToggle) Send(0); return; }
        if(!player.Loaded) { Pick(); return; }
        WithVolumePermission(!player.Playing && IsBoost(Mix),()=>{
            try { player.Toggle(); Transport(); } catch(Exception ex) { Error(ex); }
        });
    }
    void Scrub(MouseEventArgs e)
    {
        if(External) { progress.Width=Math.Max(0,Math.Min(seek.Width,e.GetPosition(seek).X)); return; }
        try { player.Seek(e.GetPosition(seek).X/seek.Width*player.Duration); Transport(); } catch(Exception ex) { Error(ex); }
    }
    static string Stamp(double s)=>$"{(int)s/60}:{(int)s%60:00}";
    void Transport()
    {
        bool ext=External;
        if(ext) {
            track.Text=string.IsNullOrWhiteSpace(media.Title)?"Без названия":media.Title;
            artist.Text=media.Artist;
        } else if(player.Loaded) artist.Text="Локальный файл";
        else { track.Text="Включите музыку"; artist.Text="Или выберите файл"; }
        var art=ext?media.Cover:null;
        if(art!=null && (cover.Background as ImageBrush)?.ImageSource!=art) {
            cover.Child=null; cover.Background=new ImageBrush(art) { Stretch=Stretch.UniformToFill };
        } else if(art==null && cover.Child==null) { cover.Background=Ink(Tile); cover.Child=new Mark { Margin=new Thickness(9) }; }
        source.Visibility=player.Loaded?Visibility.Visible:Visibility.Collapsed;
        play.Content=(ext?media.Playing:player.Playing)?"\uE769":"\uE768";
        play.IsEnabled=!ext||media.CanToggle;
        prev.IsEnabled=!ext||media.CanPrevious; next.IsEnabled=!ext||media.CanNext;
        seek.Cursor=ext && !media.CanSeek?Cursors.Arrow:Cursors.Hand;
        double pos=ext?media.Position:player.Position,len=ext?media.Length:player.Duration;
        time.Text=Stamp(pos)+" / "+Stamp(len);
        if(!seek.IsMouseCaptured || !ext) progress.Width=len>0?Math.Min(seek.Width,seek.Width*pos/len):0;
    }
}

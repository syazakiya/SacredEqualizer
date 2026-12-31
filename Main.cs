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
using static SacredEqualizer.Lang;

[assembly: AssemblyTitle("Sacred Equalizer")]
[assembly: AssemblyProduct("Sacred Equalizer")]
[assembly: AssemblyVersion("2.1.11.0")]
[assembly: AssemblyFileVersion("2.1.11.0")]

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
    static void Main(string[] args)
    {
        if(args.Length==1 && args[0]==MasterModule.InstallArgument) {
            Environment.ExitCode=MasterModule.Install();
            return;
        }
        RegisterAudio();
        if(args.Length==2 && args[0]=="--after-update" && int.TryParse(args[1],out int oldId)) {
            try { using var old=System.Diagnostics.Process.GetProcessById(oldId); old.WaitForExit(8000); }
            catch(ArgumentException) { }
        }
        using var wake=new EventWaitHandle(false,EventResetMode.AutoReset,@"Local\SacredEqualizer.Show",out bool owner);
        if(!owner) { wake.Set(); return; }
        using var legacy=new Mutex(true,@"Local\SacredEqualizer.v1",out bool free);
        if(!free) { MessageBox.Show(T("Закройте прежнюю версию Sacred Equalizer."),"Sacred Equalizer"); return; }
        using var single=new Mutex(true,@"Local\SacredEqualizer.Player",out bool first);
        if(!first) { MessageBox.Show(T("Sacred Equalizer уже открыт."),"Sacred Equalizer"); return; }
        var app=new Application();
        var studio=new Studio();
        var handler=ThreadPool.RegisterWaitForSingleObject(wake,(_,_)=>studio.RequestRestore(),null,Timeout.Infinite,false);
        try { app.Run(studio); } finally { handler.Unregister(null); }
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
    string preferredSource;
    OutputMeter meter;
    LinkedProfile linked;
    // Selecting the VST or waiting for an APO reload must never remove a
    // track's local peak guard. Only the unhandled part of Master is local.
    Mix PlaybackMix()=>linked==null?Mix:new Mix { Enabled=Mix.Enabled,Master=Mix.LocalBoost };
    readonly DispatcherTimer apply=new() { Interval=TimeSpan.FromMilliseconds(165) };
    Task write=Task.CompletedTask;
    CancellationTokenSource pendingEQ;
    bool reading,closed,changed,writing;
    bool finishing,suspended,retryDetection;
    Tray tray;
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
    readonly Button presetButton,checkButton,releaseButton,bannerButton;
    readonly Canvas about=new() { Background=Ink("#16181E") };
    readonly Canvas languages=new() { Background=Ink("#16181E") };
    readonly Button languageButton;
    readonly Button[] languageOptions=new Button[Lang.Codes.Length];
    readonly System.Collections.Generic.List<Action> translations=new();
    string updateMessage;
    readonly TextBlock updateStatus,updateTitle;
    readonly Border updateBanner;
    readonly CancellationTokenSource lifetime=new();
    readonly LoadingWave loading=new();
    CancellationTokenSource foregroundUpdate;
    bool restarting;
    bool startingCheck,checking,downloading;
    Version availableVersion;
    readonly TextBlock[] checks=new TextBlock[Mix.Names.Length];
    readonly TextBlock savedCheck;
    Canvas activeDrawer;
    readonly DispatcherTimer clock=new() { Interval=TimeSpan.FromMilliseconds(125) };
    readonly DispatcherTimer save=new() { Interval=TimeSpan.FromMilliseconds(550) };
    readonly DispatcherTimer feedback=new() { Interval=TimeSpan.FromSeconds(2.5) };
    readonly Button savePreset;
    bool confirmReplacement;
    readonly TextBlock track,time,gain,caption;
    readonly TextBlock headroom;
    readonly Button masterMode;
    int? displayedModule;
    bool connectingMaster,correcting;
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
    public Studio(bool preview=false,Settings store=null,LinkedProfile previewProfile=null)
    {
        settings=store??new Settings();
        this.preview=preview;
        if(preview && previewProfile!=null) { linked=previewProfile; settings.Linked=true; settings.Current=linked.InitialMix(); }
        Title="Sacred Equalizer "+Updates.Current; FontFamily=InterfaceFont; Background=page.Background;
        System.Windows.Documents.TextElement.SetFontFamily(page,InterfaceFont);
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
        Text(surface,Updates.Current.ToString(),177,15,11,Muted).IsHitTestVisible=false;
        presetButton=Btn(surface,"Пресеты",818,9,110,()=>ShowDrawer(true,true),Tile,Light,30);
        AutomationProperties.SetName(presetButton,"Пресеты");
        gear=IconButton(surface,"\uE713","Настройки",938,4,()=>ShowDrawer(true));
        IconButton(surface,"\uE921","Свернуть в трей",991,4,()=>WindowState=WindowState.Minimized).FontSize=12;
        IconButton(surface,"\uE8BB","Закрыть",1032,4,Close).FontSize=12;
        var banner=new Canvas();
        updateBanner=Place(surface,new Border { Background=Ink("#21232D"),CornerRadius=new CornerRadius(9),Child=banner,Visibility=Visibility.Collapsed },292,4,486,40);
        updateTitle=Text(banner,"",15,10,13,Light,true);
        bannerButton=Btn(banner,"Обновить",247,5,142,DownloadUpdate,Clear,Light,30);
        Btn(banner,"Позже",397,5,82,()=>updateBanner.Visibility=Visibility.Collapsed,Clear,Muted,30);

        var face=new Canvas();
        dialPanel=Place(surface,new Border { Child=face,Background=Gradient("#181A1F","#101115",90),CornerRadius=new CornerRadius(14) },18,52,1044,236);
        Place(face,bass,-7,1); Place(face,master,809,1);
        headroom=Text(face,"",809,199,11,Muted);
        headroom.Width=242; headroom.TextAlignment=TextAlignment.Center; headroom.IsHitTestVisible=false;
        masterMode=Btn(face,"",827,195,206,ToggleMaster,Clear,Muted,29);
        masterMode.FontSize=12;
        bass.Adjust+=v=>Edit(m=>{ m.LegacyBass=false; m.Bass=v; });
        master.Adjust+=v=>{
            if(!Mix.Enabled && v>0) return;
            if(linked!=null && v>0 && (Mix.LegacyDrive || ModuleMissing() || (!Mix.SystemDrive && !player.Loaded && v>Mix.SystemMaster))) ToggleMaster();
            else if(v!=Mix.Master) Edit(m=>m.Master=v);
        };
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
        track=Text(surface,"",238,561,14,Light,true);
        artist=Text(surface,"",238,585,12,Muted);
        foreach(var line in new[]{track,artist}) { line.Width=291; line.TextTrimming=TextTrimming.CharacterEllipsis; }
        time=Text(surface,"0:00 / 0:00",540,561,12,Muted); time.Width=145;
        source=Btn(surface,"",773,555,220,SwitchSource,Clear,Muted,28);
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
        foreach(var panelMenu in new[]{languages,about,presets,drawer}) {
            Place(page,panelMenu,710,0,370,page.Height);
            panelMenu.Visibility=Visibility.Collapsed; panelMenu.RenderTransform=slide;
            string title=panelMenu==languages?"Язык":panelMenu==about?"О приложении":panelMenu==presets?"Пресеты":"Настройки";
            Text(panelMenu,title,24,23,21,Light,true).Width=280;
            var close=IconButton(panelMenu,"\uE8BB","",312,17,()=>ShowDrawer(false));
            close.FontSize=13;
            translations.Add(()=>SetTip(close,F("Закрыть: {0}",T(title))));
        }
        int[] order={1,0,2,3,4,5};
        for(int row=0;row<order.Length;row++) {
            int i=order[row];
            languageOptions[i]=Btn(languages,Lang.Names[i],24,88+row*63,322,()=>SelectLanguage(Lang.Codes[i]),h:50);
        }
        Btn(languages,"←  В настройки",24,555,322,()=>ShowDrawer(true));
        Place(about,new Mark(),24,100,62,62);
        Text(about,"Sacred Equalizer",101,102,21,Light,true);
        var versionText=Text(about,"",101,136,14,Muted);
        translations.Add(()=>versionText.Text=F("Версия {0}",Updates.Current));
        var github=Btn(about,"Проект на GitHub  ↗",24,194,322,OpenGitHub,Tile,Light,40);
        github.ToolTip=Updates.Repository;
        checkButton=Btn(about,"Проверить обновления",24,248,322,()=>CheckUpdates(),Accent,Base,42);
        updateStatus=Text(about,"",24,307,13,Muted);
        updateStatus.TextWrapping=TextWrapping.Wrap; updateStatus.Width=322;
        releaseButton=Btn(about,"Обновить",24,365,322,DownloadUpdate);
        releaseButton.Visibility=Visibility.Collapsed;
        var updateHint=Text(about,"Проверка при каждом запуске. Для установки понадобится перезапуск с вашего согласия.",24,450,13,Muted);
        updateHint.Width=322; updateHint.TextWrapping=TextWrapping.Wrap;
        Btn(about,"←  В настройки",24,555,322,()=>ShowDrawer(true));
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
        var saveHint=Text(presets,"Сохранить текущие уровни в «Мой звук»",24,585,12,Muted);
        saveHint.Width=322; saveHint.TextWrapping=TextWrapping.Wrap;
        savePreset.ToolTip="Сохранить текущие уровни в «Мой звук»";
        feedback.Tick+=(_,_)=>ClearFeedback();
        Closed+=(_,_)=>feedback.Stop();
        languageButton=Btn(drawer,"",24,111,322,()=>ShowDrawer(true,showLanguages:true));
        Text(drawer,"Звук и отображение",24,155,14,Muted,true).Width=322;
        protect=Btn(drawer,"",24,181,322,()=>Edit(m=>m.Auto=!m.Auto));
        display=Btn(drawer,"",24,223,322,()=>{
            if(!settings.Live) { settings.Live=true; settings.Dots=false; }
            else if(!settings.Dots) settings.Dots=true;
            else settings.Live=false;
            analyzer.SetLive(settings.Live); analyzer.SetDots(settings.Dots); UpdateMeter(); RenderMix(); if(!preview) Save();
        });
        display.ToolTip="Переключить: неон, точки, график EQ";
        gain=Text(drawer,"",24,79,12,Muted); gain.Width=322;
        caption=Text(drawer,"",24,56,12,Muted); caption.Width=322;
        Text(drawer,"Скорость крутилок",24,273,13,Muted,true).Width=322;
        string[] names={"Медленно","Средне","Быстро"};
        for(int i=0;i<3;i++) {
            int id=i;
            speeds[i]=Btn(drawer,names[i],24+110*i,298,102,()=>{ settings.Speed=id; StyleControls(); ScheduleSave(); },h:32);
        }
        Text(drawer,"Shift + мышь для точной настройки.\nДвойной щелчок сбрасывает уровень.",24,337,12,Muted).Width=322;
        Text(drawer,"Основной цвет",24,398,13,Muted,true).Width=322;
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
        Btn(drawer,"О приложении  ›",24,581,322,()=>ShowDrawer(true,showAbout:true),Clear,Muted);
        PreviewKeyDown+=(_,e)=>{
            if(correcting) { if(e.Key!=Key.System) e.Handled=true; return; }
            if(loading.Active) {
                if(e.Key==Key.Escape && !restarting) { foregroundUpdate?.Cancel(); EndLoading(); }
                if(e.Key!=Key.System) e.Handled=true;
                return;
            }
            if(connectingMaster) { e.Handled=true; return; }
            if(prompt!=null) {
                if(e.Key==Key.Escape) { cancelPrompt(); e.Handled=true; }
                else if(e.Key==Key.O && Keyboard.Modifiers==ModifierKeys.Control) e.Handled=true;
                return;
            }
            if(e.Key==Key.Escape && open) { ShowDrawer(activeDrawer==about || activeDrawer==languages); e.Handled=true; }
            else if(!open && e.Key==Key.Space) { Toggle(); e.Handled=true; }
            else if(!open && e.Key==Key.O && Keyboard.Modifiers==ModifierKeys.Control) { Pick(); e.Handled=true; }
        };
        AllowDrop=true;
        Drop+=(_,e)=>{ if(!loading.Active && !connectingMaster && !open && prompt==null && e.Data.GetData(DataFormats.FileDrop) is string[] paths) Queue(paths); };
        player.Ended+=error=>Dispatcher.BeginInvoke(new Action(()=>{
            if(closed || player.Playing || !player.Loaded) return;
            if(error!=null) Error(error);
            else if(index+1<files.Length) LoadTrack(index+1);
            else player.Seek(0);
            Transport();
        }));
        clock.Tick+=(_,_)=>{ if(loading.Active) return; Transport(); if(!reading && DateTime.UtcNow>=nextScan) ScanMedia(); };
        save.Tick+=(_,_)=>Save(); apply.Tick+=(_,_)=>ApplySystem();
        if(!preview) {
            bool settingsRead=true;
            try { settings.Load(); } catch(Exception ex) { settingsRead=false; Loaded+=(_,_)=>Error(ex); }
            try {
                linked=LinkedProfile.Detect();
                if(linked!=null) {
                    settings.Linked=true;
                    settings.Current=linked.InitialMix();
                }
            } catch(Exception ex) {
                retryDetection=ex is IOException io && ProfileFiles.Busy(io);
                settings.Current.Enabled=false; settings.Current.Master=0;
                Loaded+=(_,_)=>Error(ex);
            }
            Activated+=(_,_)=>{ if(!closed && !connectingMaster && linked!=null) ShowModuleState(refresh:true); };
            Loaded+=async (_,_)=>{
                tray??=new Tray(RequestRestore,()=>Dispatcher.BeginInvoke(new Action(Close)));
                if(linked?.NeedsCorrection==true) {
                    // Do not show corrected controls as active until the old profile is fixed.
                    Notice("Сброс системного усилителя","Поставьте музыку на паузу и убавьте громкость. Убрать усилитель из старого профиля и сохранить EQ? При отмене обработка отключится и плеер закроется.",async ()=>{
                        correcting=true; BeginLoading();
                        try {
                            await (write=WriteProfile(Mix));
                            if(!closed) { EndLoading(); RenderMix(); ScheduleSave(); StartServices(); }
                        } catch(Exception ex) { if(!closed) { EndLoading(); MessageBox.Show(this,ex.Message,"Sacred Equalizer"); Close(); } }
                        finally { correcting=false; }
                    },Close,"Сбросить до 0 дБ");
                    return;
                }
                bool intro=prompt==null && SystemParameters.ClientAreaAnimation;
                if(intro) BeginLoading();
                StartServices();
                if(intro) {
                    await Task.Delay(820);
                    if(!closed && foregroundUpdate==null && !restarting) EndLoading();
                }
            };
            StateChanged+=(_,_)=>SyncVisibility();
            Closing+=async (_,e)=>{
                if(finishing) return;
                e.Cancel=true;
                if(closed) return;
                closed=true; apply.Stop(); clock.Stop(); feedback.Stop(); analyzer.Listen(false);
                if(!restarting) pendingEQ?.Cancel();
                meter?.Dispose(); meter=null;
                foregroundUpdate?.Cancel();
                var pendingMix=changed?Mix:null;
                var bypass=(linked!=null || retryDetection) && !restarting;
                var data=save.IsEnabled || (settings.Linked && settingsRead)?settings.Snapshot():null;
                save.Stop(); page.IsEnabled=false;
                await Task.Yield();
                try {
                    try { await write; }
                    catch(Exception) when(pendingMix!=null || bypass) { /* Still commit the latest edit on exit. */ }
                    if(!bypass && pendingMix!=null) await WriteProfile(pendingMix);
                } catch(Exception ex) { System.Diagnostics.Trace.WriteLine(ex.Message); }
                if(bypass) await DisableOnExit();
                if(data!=null) {
                    try { await Task.Run(()=>settings.Save(data)); }
                    catch(Exception ex) { MessageBox.Show(ex.Message,Title,MessageBoxButton.OK,MessageBoxImage.Warning); }
                }
                finishing=true; Close();
            };
            Closed+=(_,_)=>{ lifetime.Cancel(); lifetime.Dispose(); player.Dispose(); tray?.Dispose(); };
        }
        BindLabels(page);
        if(!settings.Live) analyzer.SetLive(false);
        ApplyLanguage();
        StyleControls();
        Place(page,loading,0,0,page.Width,page.Height);
        Closed+=(_,_)=>loading.Stop();
    }
    async Task DisableOnExit()
    {
        while(true) {
            try {
                // After a startup sharing violation only use a freshly verified
                // profile and its own controls, never the fallback player mix.
                var profile=linked??await Task.Run(LinkedProfile.Detect);
                if(profile!=null) await profile.BypassAsync(linked!=null?Mix:profile.Current);
                return;
            } catch(Exception ex) {
                string message=T("Не удалось отключить EQ. Повторить попытку? При выборе «Нет» обработка может остаться включённой после выхода.");
                if(MessageBox.Show(message+"\n\n"+T(ex.Message),Title,MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.Yes)!=MessageBoxResult.Yes) return;
            }
        }
    }
    static void SetTip(Button button,string text)
    {
        button.ToolTip=text; AutomationProperties.SetName(button,text);
    }
    // Bind only fixed controls, before any file names or Spotify metadata are displayed.
    void BindLabels(UIElement node)
    {
        if(node is Panel panel) foreach(UIElement item in panel.Children) BindLabels(item);
        else if(node is Border border && border.Child!=null) BindLabels(border.Child);
        else if(node is TextBlock text && Lang.Has(text.Text)) {
            string key=text.Text;
            translations.Add(()=>text.Text=T(key));
        } else if(node is Button b) {
            if(b.Content is string key && Lang.Has(key)) translations.Add(()=>b.Content=T(key));
            if(b.ToolTip is string tip && Lang.Has(tip)) translations.Add(()=>{
                b.ToolTip=T(tip);
                if(!string.IsNullOrEmpty(AutomationProperties.GetName(b))) AutomationProperties.SetName(b,T(tip));
            });
        }
    }
    void SelectLanguage(string code)
    {
        if(settings.Locale!=code) {
            var old=settings.Locale;
            settings.Locale=code;
            if(!preview) {
                try { settings.Save(settings.Snapshot()); save.Stop(); }
                catch(Exception ex) { settings.Locale=old; Error(ex); return; }
            }
            ApplyLanguage();
        }
        ShowDrawer(true);
    }
    void ApplyLanguage()
    {
        Lang.Code=settings.Locale;
        foreach(var translate in translations) translate();
        AutomationProperties.SetName(presetButton,T("Пресеты"));
        for(int i=0;i<languageOptions.Length;i++) {
            bool current=Lang.Codes[i]==Lang.Code;
            languageOptions[i].Content=Lang.Names[i]+(current?"   ✓":"");
            Highlight(languageOptions[i],current);
        }
        languageButton.Content=T("Язык")+"    ·    "+Lang.Names[Array.IndexOf(Lang.Codes,Lang.Code)]+"  ›";
        bass.Localize(); master.Localize(); foreach(var f in bands) f.Localize();
        if(checking) checkButton.Content=T("Проверяю…");
        if(downloading) bannerButton.Content=releaseButton.Content=T("Загрузка…");
        if(availableVersion!=null) updateTitle.Text=F("Доступна версия {0}",availableVersion);
        updateStatus.Text=updateMessage!=null?T(updateMessage):availableVersion!=null?updateTitle.Text:"";
        RenderMix(); Transport();
        foreach(var panel in new[]{surface,drawer,presets,about,languages}) panel.InvalidateMeasure();
    }
    internal void RequestRestore()
    {
        if(!Dispatcher.HasShutdownStarted) Dispatcher.BeginInvoke(new Action(()=>{
            if(closed) return;
            if(!IsVisible) Show();
            if(WindowState==WindowState.Minimized) WindowState=WindowState.Normal;
            Activate();
        }));
    }
    void StartServices()
    {
        if(linked!=null && !Mix.Enabled) {
            // An update can restart the UI while the audio engine still has
            // the previous EQ loaded. Re-announce the existing bypass once.
            changed=true;
            ApplySystem();
        }
        SyncVisibility();
        if(!startingCheck) { startingCheck=true; CheckUpdates(true); }
    }
    void SyncVisibility()
    {
        if(closed || linked?.NeedsCorrection==true) return;
        suspended=WindowState==WindowState.Minimized;
        if(loading.Active) loading.Animate(!suspended);
        analyzer.Listen(!suspended);
        if(suspended) {
            clock.Stop();
            if(tray?.Ready==true && IsVisible) Hide();
        } else {
            clock.Start(); ScanMedia();
        }
        UpdateMeter();
    }
    void OpenGitHub()
    {
        try {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(Updates.Repository) { UseShellExecute=true });
        } catch(Exception ex) { Error(ex); }
    }
    internal void BeginLoading()
    {
        analyzer.FreezeFrame(true);
        loading.Show(T("Загрузка…"));
    }
    internal void EndLoading()
    {
        loading.Stop();
        analyzer.FreezeFrame(false);
    }
    internal async Task<TResult> WithLoading<TResult>(Func<CancellationToken,Task<TResult>> work)
    {
        using var cancel=CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        foregroundUpdate=cancel;
        BeginLoading();
        try {
            var duration=Task.Delay(SystemParameters.ClientAreaAnimation?540:0,cancel.Token);
            var result=await Task.Run(()=>work(cancel.Token),cancel.Token);
            await duration;
            cancel.Token.ThrowIfCancellationRequested();
            return result;
        } catch(OperationCanceledException) when(cancel.IsCancellationRequested) {
            return default;
        } finally {
            foregroundUpdate=null;
            EndLoading();
        }
    }
    async void DownloadUpdate()
    {
        if(closed || checking || downloading || availableVersion==null || preview) return;
        var target=availableVersion;
        downloading=true;
        bannerButton.IsEnabled=releaseButton.IsEnabled=checkButton.IsEnabled=false;
        bannerButton.Content=releaseButton.Content=T("Загрузка…");
        try {
            var data=await WithLoading(token=>Updates.Download(target,token));
            if(data==null || closed || prompt!=null) return;
            Notice("Обновление готово",F("Версия {0} проверена. Перезапустить Sacred Equalizer для установки? Локальное воспроизведение остановится. Настройки и пресеты сохранятся.",target),async ()=>{
                BeginLoading();
                await Dispatcher.Yield(DispatcherPriority.Background);
                if(closed) return;
                try {
                    // Commit the last edit before starting another process. A
                    // failed write must not be silently discarded on restart.
                    if(linked!=null && (writing || changed)) {
                        apply.Stop();
                        await write;
                        if(closed || prompt!=null) return;
                        if(changed) {
                            changed=false;
                            await (write=WriteProfile(Mix));
                        }
                    }
                    if(closed || prompt!=null) return;
                    Updates.Restart(target,data); restarting=true; Close();
                } catch(Exception ex) {
                    if(!closed) {
                        write=Task.CompletedTask;
                        if(changed) apply.Start();
                        if(prompt==null) Error(ex);
                    }
                } finally { if(!closed) EndLoading(); }
            },acceptLabel:"Перезапустить");
        } catch(Exception ex) {
            if(!closed && prompt==null) Notice("Не удалось обновить",ex is InvalidDataException?ex.Message:"Загрузка не удалась. Проверьте интернет и повторите попытку.");
        } finally {
            downloading=false;
            bannerButton.Content=releaseButton.Content=T("Обновить");
            bannerButton.IsEnabled=releaseButton.IsEnabled=checkButton.IsEnabled=true;
        }
    }
    async void CheckUpdates(bool background=false)
    {
        if(checking || downloading || closed) return;
        checking=true; checkButton.IsEnabled=false; checkButton.Content=T("Проверяю…");
        updateStatus.Text="";
        try {
            var token=lifetime.Token;
            var latest=background?await Task.Run(()=>Updates.Latest(token),token):await WithLoading(Updates.Latest);
            if(!closed && latest!=null) ShowUpdateResult(latest);
        } catch(Exception) {
            if(!closed) updateStatus.Text=T(updateMessage="Не удалось проверить релизы на GitHub. Попробуйте позже.");
        } finally {
            checking=false; checkButton.IsEnabled=true; checkButton.Content=T("Проверить обновления");
        }
    }
    internal void ShowUpdateResult(Version latest)
    {
        bool newer=latest>Updates.Current;
        availableVersion=newer?latest:null;
        releaseButton.Visibility=newer?Visibility.Visible:Visibility.Collapsed;
        updateTitle.Text=F("Доступна версия {0}",latest);
        updateMessage=newer?null:"Установлена актуальная версия.";
        updateStatus.Text=newer?updateTitle.Text:T(updateMessage);
        updateBanner.Visibility=newer && !(open && activeDrawer==about)?Visibility.Visible:Visibility.Collapsed;
        if(updateBanner.IsVisible && !preview && SystemParameters.ClientAreaAnimation)
            updateBanner.BeginAnimation(OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(180)));
    }
    void UpdateMeter()
    {
        if(!preview && !closed && !player.Loaded && settings.Live && WindowState!=WindowState.Minimized) meter??=new OutputMeter();
        else { meter?.Dispose(); meter=null; }
    }
    void SwitchSource()
    {
        if(player.Loaded) {
            player.Dispose(); files=Array.Empty<string>(); media=null; DiscardLocalBoost(); RenderMix(); Transport(); UpdateMeter();
        } else if(media!=null) {
            int index=Array.IndexOf(media.Choices,preferredSource)+1;
            preferredSource=index<media.Choices.Length?media.Choices[index]:null;
        }
        nextScan=DateTime.MinValue;
        ScanMedia();
    }
    void DiscardLocalBoost()
    {
        if(linked==null || Mix.LocalBoost==0) return;
        var next=Mix.Copy(); next.Master=next.SystemMaster;
        settings.Current=next;
    }
    async void ScanMedia()
    {
        if(reading || closed || suspended || player.Loaded) return;
        reading=true;
        string requested=preferredSource;
        try {
            var info=await Task.Run(()=>remote.Read(requested));
            if(closed || suspended || player.Loaded || requested!=preferredSource) return;
            if(info?.Source!=requested) preferredSource=null;
            media=info;
            if(!loading.Active) Transport();
        } finally { reading=false; nextScan=requested==preferredSource?DateTime.UtcNow.AddMilliseconds(850):DateTime.MinValue; }
    }
    async void Send(int delta,double? seconds=null)
    {
        if(!await MediaRemote.Command(media,delta,seconds)) { nextScan=DateTime.MinValue; return; }
        if(!closed) ScanMedia();
    }
    internal async Task WriteProfile(Mix snapshot)
    {
        if(!snapshot.Enabled) {
            await linked.BypassAsync(snapshot);
            return;
        }
        // GraphicEQ can still be active at zero Master. Every active write
        // needs a cancellation token, including retries while the file is busy.
        using var pending=new CancellationTokenSource();
        pendingEQ=pending;
        var cancel=pending.Token;
        bool notify=linked.NeedsCorrection ||
            (linked.Current.Enabled && snapshot.SystemMaster<linked.Current.SystemMaster);
        try {
            await Task.Run(()=>linked.Apply(snapshot,cancel));
            if(!notify) return;
            await Task.Delay(120,cancel);
            if(!closed && !changed) await Task.Run(linked.NotifyChange);
        } catch(OperationCanceledException) when(cancel.IsCancellationRequested) { }
        finally { if(pendingEQ==pending) pendingEQ=null; }
    }
    async void ApplySystem()
    {
        bool removing=linked.Current.UsesSystemEffect && !Mix.UsesSystemEffect;
        if(writing || closed || !changed || (!removing && Mix.Enabled && Mouse.Captured is Fader)) return;
        apply.Stop(); changed=false;
        var snapshot=Mix;
        writing=true;
        try { await (write=WriteProfile(snapshot)); }
        catch(Exception ex) {
            if(closed) return;
            write=Task.CompletedTask;
            if(changed) return; // Never roll back a newer power-off request.
            apply.Stop(); changed=false;
            displayedModule=null;
            settings.Current=linked.InitialMix(); RenderMix(); ScheduleSave(); Error(ex);
        } finally {
            writing=false;
            if(changed && !closed) {
                if(!Mix.Enabled || (snapshot.UsesSystemEffect && !Mix.UsesSystemEffect)) ApplySystem();
                else if(!apply.IsEnabled) apply.Start();
            }
        }
    }
    void StyleControls()
    {
        Accent=Themes[settings.Theme];
        for(int i=0;i<languageOptions.Length;i++) Highlight(languageOptions[i],Lang.Codes[i]==Lang.Code);
        checkButton.Background=Ink(Accent); updateTitle.Foreground=Ink(Accent);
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
    internal void ShowDrawer(bool show,bool showPresets=false,bool showAbout=false,bool showLanguages=false)
    {
        var target=showLanguages?languages:showAbout?about:showPresets?presets:drawer;
        if(open==show && (!show || target==activeDrawer)) return;
        ClearFeedback();
        open=show; surface.IsEnabled=!show;
        if(show) {
            activeDrawer.Visibility=Visibility.Collapsed;
            activeDrawer=target;
            shade.Visibility=activeDrawer.Visibility=Visibility.Visible;
            if(target==about) updateBanner.Visibility=Visibility.Collapsed;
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
        bass.SetLevel(Mix.Bass,animate);
        master.SetLevel(linked!=null && !player.Loaded?Mix.SystemMaster:Mix.Master,animate);
        for(int i=0;i<bands.Length;i++) bands[i].SetLevel(Mix.Bands[i],animate);
        analyzer.Set(Mix); player.Apply(PlaybackMix());
        MarkPresets();
        SetTip(power,T(Mix.Enabled?"Выключить обработку":"Включить обработку"));
        power.Foreground=Ink(Mix.Enabled?Accent:Muted);
        protect.Content=T("Автокомпенсация: ")+T(Mix.Auto?"вкл.":"выкл.");
        display.Content=T("Визуализатор: ")+T(!analyzer.Live?"график EQ":settings.Dots?"точки":"неон");
        int preamp=PlaybackLevel(Mix);
        ShowModuleState();
        headroom.Text=Mix.Enabled && linked==null && Mix.Reserve>0?T("Компенсация: ")+Signed(-Mix.Reserve)+" "+T("дБ"):"";
        gain.Text=Mix.Enabled?T("Предусиление: ")+Signed(preamp)+" "+T("дБ"):T("Обработка отключена");
        bool warn=settings.VolumeWarnings && Mix.Enabled && Mix.Peak+preamp>0;
        string mode=linked!=null?"EQ Windows":"EQ плеера";
        caption.Text=T(mode)+" · "+T(warn?"Высокое усиление":linked!=null?"профиль Equalizer APO":"только локальные файлы");
        caption.Foreground=Ink(warn?"#FFB077":Muted);
        warningToggle.Content=T("Предупреждения о громкости: ")+T(settings.VolumeWarnings?"вкл.":"выкл.");
        warningToggle.Foreground=Ink(settings.VolumeWarnings?Accent:Muted);
    }
    // Only cache the UI indicator. Reading the DLL on every wheel tick stalls
    // the dispatcher. LinkedProfile independently verifies every active write.
    bool ModuleMissing(bool refresh=false)
    {
        if(refresh || displayedModule!=Mix.DriveVersion)
            displayedModule=linked.ModuleReady(Mix)?Mix.DriveVersion:null;
        return !displayedModule.HasValue;
    }
    void ShowModuleState(bool refresh=false)
    {
        masterMode.Visibility=linked!=null?Visibility.Visible:Visibility.Collapsed;
        if(linked==null) return;
        bool missing=ModuleMissing(refresh);
        masterMode.Content=T(missing?"Модуль недоступен  ›":Mix.LegacyDrive?"Обновить усилитель  ›":!Mix.Enabled?"Обработка отключена":
            Mix.SystemDrive?(Mix.Master==0?"Без усиления · 0 дБ":"Усилитель Windows: вкл."):"Усилить весь звук  ›");
        masterMode.Foreground=Ink(missing?"#FFB077":Mix.UsesSystemEffect?Accent:Light);
        SetTip(masterMode,T(missing?"Восстановить усилитель":Mix.LegacyDrive?"Обновить усилитель  ›":!Mix.Enabled?"Включить обработку":Mix.SystemDrive?"Отключить усилитель":"Подключить усилитель"));
    }
    void MarkPresets()
    {
        bool saved=settings.Favorite!=null && Mix.SameProfile(settings.Favorite);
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
    void Notice(string title,string body,Action accept=null,Action decline=null,string acceptLabel="Разрешить до выхода",Action disconnect=null)
    {
        if(closed) return;
        if(loading.Active) EndLoading();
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
        Text(card,T(title),65,22,19,Light,true);
        var message=Text(card,T(body),26,69,14,"#CDD1DE");
        message.Width=406; message.TextWrapping=TextWrapping.Wrap; message.LineHeight=21;
        message.MaxHeight=89; message.TextTrimming=TextTrimming.CharacterEllipsis; message.ToolTip=message.Text;
        void Finish(Action callback) {
            page.Children.Remove(prompt); prompt=null; cancelPrompt=null;
            activeDrawer.IsEnabled=shade.IsEnabled=true; surface.IsEnabled=!open;
            if(previous!=null) Keyboard.Focus(previous);
            callback?.Invoke();
        }
        cancelPrompt=()=>Finish(decline);
        Button cancel=null;
        if(disconnect!=null) {
            message.MaxHeight=64;
            Btn(card,T("Отключить усилитель"),26,134,406,()=>Finish(disconnect),Clear,Muted,30);
        }
        if(accept!=null) cancel=Btn(card,T("Отмена"),26,170,139,cancelPrompt,Tile,Light,38);
        var ok=Btn(card,T(accept==null?"Понятно":acceptLabel),176,170,256,()=>Finish(accept),Accent,Base,38);
        (cancel??ok).Focus();
        if(!preview && SystemParameters.ClientAreaAnimation)
            prompt.BeginAnimation(OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(135)));
    }
    static bool IsBoost(Mix m)=>m.Enabled && (m.Risk || m.Master>0 || !m.Auto);
    void WithVolumePermission(bool risky,Action action,string detail=null)
    {
        if(!settings.VolumeWarnings || !risky || volumeChoice==VolumeChoice.Allowed) { action(); return; }
        if(volumeChoice==VolumeChoice.Declined) {
            Mouse.Capture(null);
            ShowDrawer(true);
            allowVolume.Focus();
            return;
        }
        if(detail!=null) {
            Notice("Громкость может вырасти",detail,action,acceptLabel:"Применить");
            return;
        }
        Notice("Громкость может вырасти",
            "Сначала убавьте громкость колонок или наушников. Усиление может резко поднять уровень звука.\n\nБольше не спрашивать до закрытия приложения?",
            ()=>{ volumeChoice=VolumeChoice.Allowed; action(); },
            ()=>{ volumeChoice=VolumeChoice.Declined; allowVolume.Visibility=Visibility.Visible; });
    }
    void ToggleMaster()
    {
        if(closed || connectingMaster || linked==null) return;
        bool missing=ModuleMissing(refresh:true);
        if(!missing && !Mix.LegacyDrive) {
            if(!Mix.Enabled) { Edit(m=>m.Enabled=true); return; }
            if(Mix.SystemDrive) { Edit(m=>m.SetSystemDrive(false)); return; }
        }
        Notice(missing?"Восстановить усилитель":"Подключить усилитель",
            "Поставьте музыку на паузу и убавьте громкость. Windows запросит установку Sacred Master 4 для Equalizer APO. Усиление начнётся с 0 дБ.",
            ConnectMaster,acceptLabel:"Подключить",disconnect:Mix.SystemDrive?()=>Edit(m=>m.SetSystemDrive(false)):null);
    }
    async void ConnectMaster()
    {
        if(preview) return;
        connectingMaster=true; surface.IsEnabled=false;
        try {
            // An earlier disconnect must reach disk before a missing DLL is
            // restored: otherwise the old profile could reactivate its gain.
            if(writing) await write;
            if(closed || prompt!=null) return;
            if(linked.Current.UsesSystemEffect || Mix.UsesSystemEffect) {
                // Remove the VST reference entirely before restoring the DLL.
                apply.Stop(); changed=false;
                var zero=Mix.Copy(); zero.SetSystemDrive(false);
                await (write=WriteProfile(zero));
                if(closed) return;
                settings.Current=zero; RenderMix(); ScheduleSave();
            } else if(changed) {
                apply.Stop(); changed=false;
                await (write=WriteProfile(Mix));
                if(closed) return;
            }
            bool ready=await MasterModule.EnsureInstalled();
            if(closed) return;
            if(!ready) throw new IOException(T("Не удалось установить Sacred Master. Проверьте папку Equalizer APO и разрешения Windows."));
            Edit(m=>m.SetSystemDrive(true));
        } catch(System.ComponentModel.Win32Exception ex) when(ex.NativeErrorCode==1223) { /* User cancelled UAC. */ }
        catch(Exception ex) {
            if(!closed) {
                write=Task.CompletedTask;
                displayedModule=null;
                settings.Current=linked.InitialMix(); RenderMix(); ScheduleSave(); Error(ex);
            }
        }
        finally { connectingMaster=false; if(!closed) surface.IsEnabled=!open && prompt==null; }
    }
    int PlaybackLevel(Mix m)=>!m.Enabled?0:linked==null?m.Preamp:m.SystemLevel+(player.Loaded?m.LocalBoost:0);
    void Edit(Action<Mix> change,bool animate=false)
    {
        var next=Mix.Copy(); change(next);
        if(!next.Enabled || !Mix.Enabled || next.LegacyDrive) next.Master=0;
        if(linked!=null && !player.Loaded && !next.SystemDrive) next.Master=next.SystemMaster;
        int jump=PlaybackLevel(next)-PlaybackLevel(Mix);
        double maxRise=jump;
        for(int i=0;i<Mix.Knots.Length;i++)
            maxRise=Math.Max(maxRise,jump+(next.Enabled?next.Gain(i):0)-(Mix.Enabled?Mix.Gain(i):0));
        bool lowering=next.Enabled && Mix.Enabled && next.Master<Mix.Master && jump<=0;
        void Commit() {
            // Connecting at zero must not reload the audio engine just to add
            // a comment. Persist the selection on the next edit or full exit.
            bool selectionOnly=linked!=null && !writing && !changed && next.Master==0 && Mix.Master==0 &&
                next.DriveVersion!=Mix.DriveVersion && next.LegacyBass==Mix.LegacyBass && next.Encode()==Mix.Encode();
            pendingEQ?.Cancel();
            ClearFeedback(); settings.Current=next; RenderMix(animate);
            if(linked!=null && !preview && !selectionOnly) {
                changed=true; apply.Stop();
                if(!next.Enabled || lowering) ApplySystem();
                if(changed && next.Enabled) apply.Start();
            }
            ScheduleSave();
        }
        bool removesGuard=Mix.UsesSystemEffect && (!next.Enabled || !next.SystemDrive);
        WithVolumePermission(removesGuard || maxRise>=12 || jump>=6 || (IsBoost(next) && !lowering),Commit,
            maxRise>=12 || next.Master-Mix.Master>=6?F("На отдельных частотах усиление может вырасти на {0} дБ. Убавьте громкость перед подтверждением.",Math.Ceiling(maxRise)):null);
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
        if(original!=null && !original.SameProfile(Mix) && !confirmReplacement) {
            confirmReplacement=true;
            savePreset.Content=T("Заменить?");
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
        savePreset.Content=T("Сохранено");
        savePreset.Foreground=Ink(Accent);
        feedback.Start();
    }
    void ClearFeedback()
    {
        feedback.Stop(); confirmReplacement=false;
        savePreset.Content=T("Сохранить"); savePreset.Foreground=Ink(Light);
    }
    void Recall()
    {
        var f=settings.Favorite;
        if(f==null) { Notice("Мой звук","Настройте звук и нажмите «Сохранить»."); return; }
        Edit(m=>m.RestoreFavorite(f),true);
    }
    void Error(Exception ex) => Notice("Не удалось выполнить действие",ex is IOException io && ProfileFiles.Busy(io)
        ? "Файл занят другой программой. Закройте её и повторите действие.":ex.Message);
    void Pick()
    {
        var dialog=new OpenFileDialog { Title=T("Открыть музыку"),Filter=T("Музыка|")+Formats,Multiselect=true };
        if(dialog.ShowDialog(this)==true) Queue(dialog.FileNames);
    }
    void Queue(string[] paths)
    {
        var accepted=paths.Where(p=>Formats.Split(';').Contains("*"+Path.GetExtension(p),StringComparer.OrdinalIgnoreCase)).ToArray();
        if(accepted.Length==0) { Notice("Выберите музыку","Выберите музыкальные файлы, например MP3, FLAC или WAV."); return; }
        ConfirmPlayback(()=>{ files=accepted; LoadTrack(0); });
    }
    internal void ConfirmPlayback(Action start)
    {
        WithVolumePermission(IsBoost(Mix),start,Mix.Master>=12
            ?F("Общее усиление: +{0} дБ. Убавьте громкость перед запуском трека.",Mix.Master):null);
    }
    void LoadTrack(int i)
    {
        index=i;
        try {
            player.Open(files[i],PlaybackMix());
            track.Text=(files.Length>1?$"{i+1}/{files.Length}    ":"")+Path.GetFileNameWithoutExtension(files[i]);
            player.Toggle();
        } catch(Exception ex) { player.Dispose(); DiscardLocalBoost(); track.Text=T("Не удалось открыть трек"); Error(ex); }
        RenderMix(); Transport(); UpdateMeter();
    }
    void Skip(int delta)
    {
        if(External) { Send(delta); return; }
        if(files.Length==0) { Pick(); return; }
        ConfirmPlayback(()=>LoadTrack((index+delta+files.Length)%files.Length));
    }
    void Toggle()
    {
        if(External) { if(media.CanToggle) Send(0); return; }
        if(!player.Loaded) { Pick(); return; }
        void TogglePlayer() {
            try { player.Toggle(); Transport(); } catch(Exception ex) { Error(ex); }
        }
        if(player.Playing) TogglePlayer(); else ConfirmPlayback(TogglePlayer);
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
            track.Text=string.IsNullOrWhiteSpace(media.Title)?T("Без названия"):media.Title;
            artist.Text=media.TitleOnly?T("Вкладка браузера · только название"):media.Artist;
        } else if(player.Loaded) artist.Text=T("Локальный файл");
        else { track.Text=T("Включите музыку"); artist.Text=T("Или выберите файл"); }
        var art=ext?media.Cover:null;
        if(art!=null && (cover.Background as ImageBrush)?.ImageSource!=art) {
            cover.Child=null; cover.Background=new ImageBrush(art) { Stretch=Stretch.UniformToFill };
        } else if(art==null && cover.Child==null) { cover.Background=Ink(Tile); cover.Child=new Mark { Margin=new Thickness(9) }; }
        source.Visibility=player.Loaded || ext?Visibility.Visible:Visibility.Collapsed;
        source.IsEnabled=!ext || media.Choices.Length>1 || preferredSource!=null;
        if(ext) {
            string label=media.Source.Length>19?media.Source.Substring(0,18)+"…":media.Source;
            source.Content=(preferredSource==null?T("Авто")+" · ":"")+label+(source.IsEnabled?"  ↻":"");
            source.ToolTip=source.IsEnabled?T("Сменить источник")+": "+string.Join(" · ",media.Choices):media.Source;
        } else { source.Content=T("К медиапанели"); source.ToolTip=null; }
        play.Content=(ext?media.Playing:player.Playing)?"\uE769":"\uE768";
        play.IsEnabled=!ext||media.CanToggle;
        prev.IsEnabled=!ext||media.CanPrevious; next.IsEnabled=!ext||media.CanNext;
        foreach(var control in new[]{prev,play,next}) control.Opacity=control.IsEnabled?1:.4;
        seek.Cursor=ext && !media.CanSeek?Cursors.Arrow:Cursors.Hand;
        double pos=ext?media.Position:player.Position,len=ext?media.Length:player.Duration;
        time.Text=ext && media.TitleOnly?"":Stamp(pos)+" / "+Stamp(len);
        seek.Visibility=ext && media.TitleOnly?Visibility.Hidden:Visibility.Visible;
        if(!seek.IsMouseCaptured || !ext) progress.Width=len>0?Math.Min(seek.Width,seek.Width*pos/len):0;
    }
}

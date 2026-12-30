using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shell;
using System.Windows.Threading;
using Microsoft.Win32;
using static SacredEqualizer.Art;

[assembly: AssemblyTitle("Sacred Equalizer")]
[assembly: AssemblyProduct("Sacred Equalizer")]
[assembly: AssemblyVersion("1.1.0.0")]
[assembly: AssemblyFileVersion("1.1.0.0")]

namespace SacredEqualizer;

internal static class Program
{
    [STAThread]
    static void Main()
    {
        using var single = new Mutex(true, @"Local\SacredEqualizer.v1", out bool first);
        if (!first) { MessageBox.Show("Sacred Equalizer уже открыт.", "Sacred Equalizer"); return; }
        var app = new Application();
        app.Run(new Studio());
    }
}

internal sealed class Studio : Window
{
    readonly Settings settings = new();
    Mix Mix => settings.Current;
    readonly Fader bass = new("Бас",true,true), master = new("Общее усиление",true);
    readonly Analyzer analyzer = new();
    readonly Fader[] bands = new Fader[10];
    readonly Button[] tones = new Button[Mix.Names.Length];
    readonly DispatcherTimer timer = new() { Interval = TimeSpan.FromMilliseconds(75) };
    Task pending=Task.CompletedTask;
    readonly Canvas page = new() { Width = 1080, Height = 650, Background = Ink("#08090B") };
    readonly TextBlock status, gain;
    readonly Button power, protect, connect, favorite;
    readonly Border hero;
    Border sheet;
    Apo apo;
    bool linked, confirmed, failed;
    const string Blue = "#60E7D3", Light = "#EEF0F6", Muted = "#A1A9BA", Tile = "#202329", Base = "#0B1013";

    static T Place<T>(Canvas host, T element, double x, double y, double width = 0, double height = 0) where T : FrameworkElement
    {
        if(width>0) element.Width=width;
        if(height>0) element.Height=height;
        Canvas.SetLeft(element,x); Canvas.SetTop(element,y); host.Children.Add(element); return element;
    }
    static TextBlock Text(Canvas host,string text,double x,double y,double size=13,string color=Light,bool bold=false)
    {
        return Place(host,new TextBlock { Text=text, FontSize=size, Foreground=Ink(color), FontWeight=bold ? FontWeights.SemiBold : FontWeights.Normal },x,y);
    }
    static ControlTemplate ButtonTemplate()
    {
        var round = new FrameworkElementFactory(typeof(Border));
        round.SetValue(Border.CornerRadiusProperty,new CornerRadius(5));
        round.SetValue(Border.BackgroundProperty,new TemplateBindingExtension(BackgroundProperty));
        var child = new FrameworkElementFactory(typeof(ContentPresenter));
        child.SetValue(HorizontalAlignmentProperty,HorizontalAlignment.Center);
        child.SetValue(VerticalAlignmentProperty,VerticalAlignment.Center);
        round.AppendChild(child);
        var template = new ControlTemplate(typeof(Button)) { VisualTree=round };
        foreach (var state in new[] { IsMouseOverProperty, Button.IsPressedProperty, IsKeyboardFocusedProperty })
        {
            var trigger = new Trigger { Property=state, Value=true };
            trigger.Setters.Add(new Setter(OpacityProperty, state == Button.IsPressedProperty ? .54 : .78));
            template.Triggers.Add(trigger);
        }
        return template;
    }
    static readonly ControlTemplate Rounded = ButtonTemplate();
    static Button ActionButton(Canvas host,string title,double x,double y,double width,Action click,string bg=Tile,string fg=Light,double height=29)
    {
        var btn = Place(host,new Button { Content=title, Template=Rounded, Foreground=Ink(fg),Background=Ink(bg),
            FontWeight=FontWeights.SemiBold, FontSize=12.5, Cursor=Cursors.Hand },x,y,width,height);
        btn.Click += (_,_) => click();
        return btn;
    }
    static void Highlight(Button btn, bool primary)
    {
        btn.Background=Ink(primary?Blue:Tile); btn.Foreground=Ink(primary?Base:Light);
    }
    public Studio(bool preview = false)
    {
        Title="Sacred Equalizer"; FontFamily=new FontFamily("Segoe UI"); Background=page.Background;
        WindowStyle=WindowStyle.None; ResizeMode=ResizeMode.CanMinimize;
        WindowChrome.SetWindowChrome(this,new WindowChrome { CaptionHeight=0, ResizeBorderThickness=new Thickness(0), GlassFrameThickness=new Thickness(0), UseAeroCaptionButtons=false });
        WindowStartupLocation=WindowStartupLocation.CenterScreen;
        var work = SystemParameters.WorkArea;
        double scale = Math.Min(1,Math.Min((work.Height-24)/page.Height,(work.Width-24)/page.Width));
        Width=page.Width*scale; Height=page.Height*scale;
        Content=new Viewbox { Child=page };
        var drag=Place(page,new Border { Background=Ink("#0D0E11") },0,0,1080,45);
        drag.MouseLeftButtonDown += (_,e) => { if (e.LeftButton == MouseButtonState.Pressed) DragMove(); };
        Place(page,new Mark { IsHitTestVisible=false },18,11,23,23);
        Text(page,Title,50,11,15,Light,true).IsHitTestVisible=false;
        Text(page,"1.1",178,14,11,Muted).IsHitTestVisible=false;
        status=Text(page,"",466,13,12,Muted);
        status.Width=384; status.TextAlignment=TextAlignment.Right;
        connect=ActionButton(page,"Подключить",865,9,108,Setup,Blue,Base,27);
        ActionButton(page,"\uE921",991,2,42,()=>WindowState=WindowState.Minimized,"#00FFFFFF",Muted,40).FontFamily=new FontFamily("Segoe MDL2 Assets");
        ActionButton(page,"\uE8BB",1034,2,42,Close,"#00FFFFFF",Muted,40).FontFamily=new FontFamily("Segoe MDL2 Assets");

        var face=new Canvas();
        hero=Place(page,new Border { Child=face,Background=Gradient("#181A1F","#0F1013",90),CornerRadius=new CornerRadius(9),BorderBrush=Ink("#2A2C32"),BorderThickness=new Thickness(1) },16,55,1048,225);
        Place(face,new Border { Background=Ink("#080A0E"),CornerRadius=new CornerRadius(5),BorderBrush=Ink("#282D36"),BorderThickness=new Thickness(1) },213,12,620,199);
        Text(face,"АНАЛИЗАТОР",228,21,11,Muted,true);
        var live=ActionButton(face,"Спектр",665,18,75,()=>{},height:23);
        var eq=ActionButton(face,"Кривая EQ",743,18,81,()=>{},height:23);
        void Mode(bool showLive) { Highlight(live,showLive); Highlight(eq,!showLive); analyzer.SetLive(showLive); }
        live.Click+=(_,_)=>Mode(true); eq.Click+=(_,_)=>Mode(false);
        Highlight(live,true);
        Place(face,analyzer,221,45,600,164);
        if(!preview) {
            Loaded+=(_,_)=>analyzer.Listen(true);
            StateChanged+=(_,_)=>analyzer.Listen(WindowState!=WindowState.Minimized);
            Closed+=(_,_)=>analyzer.Listen(false);
        }
        Place(face,bass,-13,1); Place(face,master,817,1);
        bass.Adjust += v=>Edit(m=>m.Bass=v);
        master.Adjust += v=>Edit(m=>m.Master=v);
        Text(page,"ПРЕСЕТЫ",22,298,11,Muted,true);
        int tx=107;
        int[] widths = {95,119,110,95,100,112};
        for(int i=0;i<tones.Length;i++)
        {
            int id=i;
            tones[i]=ActionButton(page,Mix.Names[i],tx,292,widths[i],()=>Edit(m=>m.Tone(id)));
            tx+=widths[i]+8;
        }
        favorite=ActionButton(page,"Мой звук",tx,292,108,Recall);
        ActionButton(page,"＋  Сохранить",930,292,134,Favorite,"#152627",Blue).ToolTip="Записать текущие уровни в «Мой звук»";

        var panel=new Canvas();
        Place(page,new Border { Background=Ink("#111317"),CornerRadius=new CornerRadius(9),Child=panel,BorderBrush=Ink("#2C2E34"),BorderThickness=new Thickness(1) },16,333,1048,265);
        Text(panel,"Эквалайзер",18,10,17,Light,true);
        Text(panel,"10 полос  ·  ±12 дБ",137,14,12,Muted);
        ActionButton(panel,"Сбросить всё",794,8,118,Reset,Tile,Muted);
        power=ActionButton(panel,"",920,8,108,()=>Edit(m=>m.Enabled=!m.Enabled));
        power.ToolTip="Включить или обойти всю обработку Sacred Equalizer";
        foreach(int db in new[]{12,6,0,-6,-12})
        {
            double y=146-db*6;
            Text(panel,Signed(db),19,y-9,12,Muted);
            Place(panel,new Border { Background=Ink(db==0 ? "#373D48":"#20242B") },55,y,972,1);
        }
        string[] labels={"31","63","125","250","500","1 кГц","2 кГц","4 кГц","8 кГц","16 кГц"};
        for(int i=0;i<10;i++)
        {
            int id=i;
            var f = bands[i] = Place(panel,new Fader(labels[i],index:i),60+i*98,52);
            f.Adjust += v=>Edit(m=>m.Bands[id]=v);
        }
        Text(panel,"Гц",19,236,12,Muted);
        protect=ActionButton(page,"",16,610,196,()=>Edit(m=>m.Auto=!m.Auto));
        protect.ToolTip="Снижает общий уровень на величину максимального подъёма частот с запасом 1 дБ. Усилитель прибавляется отдельно.";
        gain=Text(page,"",229,615,13,Muted);
        Text(page,"Shift + мышь  ·  точная настройка",704,616,12,Muted);
        ActionButton(page,"Экспорт .txt",951,610,113,Export,Tile,Light);
        timer.Tick += (_,_)=>StartWrite();
        Closing += (_,_)=>Flush();
        PreviewKeyDown += (_,e)=> { if(e.Key==Key.Escape && sheet!=null) HideSheet(); };
        if(!preview)
        {
            try { settings.Load(); Scan(); }
            catch(Exception ex) { Loaded+=(_,_)=>Error(ex); }
        }
        Refresh();
    }
    internal FrameworkElement Preview => page;

    void Scan()
    {
        apo=Apo.Detect(); linked=apo?.Linked==true;
        failed=linked && !apo.Matches(Mix.Profile());
    }
    void Refresh()
    {
        bass.Value=Mix.Bass; master.Value=Mix.Master; analyzer.Set(Mix);
        hero.Opacity=Mix.Enabled ? 1 : .59;
        for(int i=0;i<bands.Length;i++) bands[i].Value=Mix.Bands[i];
        bool saved = settings.Favorite?.Encode()==Mix.Encode();
        bool named=false;
        for(int i=0;i<tones.Length;i++) { bool same=Mix.Matches(i); named|=same; Highlight(tones[i],same); }
        Highlight(favorite,saved && !named);
        favorite.Opacity=settings.Favorite==null ? .55 : 1;
        power.Content=Mix.Enabled ? "●   Включён" : "○   Выключен";
        power.Background=Ink(Mix.Enabled?"#13312C":Tile); power.Foreground=Ink(Mix.Enabled?"#5CECBD":Muted);
        protect.Content="Автокомпенсация: "+(Mix.Auto?"вкл.":"выкл.");
        protect.Foreground=Ink(Mix.Auto?Blue:Muted);
        gain.Text=Mix.Enabled ? "Предусиление: "+Signed(Mix.Preamp)+" дБ"+(Mix.Risk?"     •     Возможна перегрузка":"") : "Обработка выключена";
        gain.Foreground=Ink(Mix.Risk?"#FFA263":Muted);
        status.Text=failed ? "Профиль не синхронизирован" : linked ? "●  Профиль подключён к APO" : "Звук Windows пока не меняется";
        status.Foreground=Ink(failed ? "#FFA263" : linked ? "#68EEC6" : Muted);
        connect.Content=linked ? "Настройки" : "Подключить"; Highlight(connect,!linked || failed);
    }
    bool Ask(string message)=>Notice(message,true);
    bool Notice(string message,bool confirm=false)
    {
        var host=new StackPanel { Margin=new Thickness(24) };
        var dialog=new Window { Owner=this, Title=Title, WindowStartupLocation=WindowStartupLocation.CenterOwner,
            WindowStyle=WindowStyle.None,ResizeMode=ResizeMode.NoResize,Width=458,SizeToContent=SizeToContent.Height,
            Background=Ink("#17191F"),ShowInTaskbar=false,Content=new Border { Child=host, BorderBrush=Ink("#454A54"),BorderThickness=new Thickness(1) } };
        host.Children.Add(new TextBlock { Text=Title, FontSize=15, FontWeight=FontWeights.SemiBold,Foreground=Ink(Blue) });
        host.Children.Add(new TextBlock { Text=message, TextWrapping=TextWrapping.Wrap, Foreground=Ink(Light), FontSize=14, Margin=new Thickness(0,16,0,22) });
        var footer=new Canvas { Height=32 };
        host.Children.Add(footer);
        if(confirm) ActionButton(footer,"Отмена",172,0,108,()=>dialog.DialogResult=false).IsCancel=true;
        ActionButton(footer,confirm?"Подтвердить":"Понятно",288,0,118,()=>dialog.DialogResult=true,Blue,Base);
        dialog.PreviewKeyDown+=(_,e)=> { if(e.Key==Key.Escape) dialog.DialogResult=false; };
        return dialog.ShowDialog()==true;
    }
    bool Approve(Mix next, bool force=false)
    {
        if(!next.Enabled || !(next.Risk || next.Master>0 || !next.Auto) || (confirmed && !force)) return true;
        Mouse.Capture(null);
        confirmed=Ask("Общее усиление и отключение компенсации могут резко поднять громкость музыки и уведомлений. Возможны искажения и повреждение слуха или динамиков.\n\nСначала убавьте громкость колонок. Разрешить усиление на этот сеанс?");
        return confirmed;
    }
    void Edit(Action<Mix> change)
    {
        var next=Mix.Copy(); change(next);
        if(!Approve(next)) return;
        settings.Current=next; Refresh();
        if(!timer.IsEnabled) timer.Start();
    }
    async void StartWrite()
    {
        if(!pending.IsCompleted) return;
        timer.Stop();
        string data=settings.Snapshot(), profile=Mix.Profile();
        var target=linked?apo:null;
        var write=pending=Task.Run(()=>{ settings.Save(data); target?.Update(profile); });
        try
        {
            await write;
            if(write==pending && failed) { failed=false; Refresh(); }
        }
        catch(Exception ex) { if(write==pending) WriteError(ex); }
    }
    void WriteError(Exception ex)
    {
        pending=Task.CompletedTask; timer.Stop(); failed=true; Refresh(); Error(ex);
    }
    void Flush()
    {
        try {
            pending.GetAwaiter().GetResult();
            if(timer.IsEnabled) { StartWrite(); pending.GetAwaiter().GetResult(); }
            pending=Task.CompletedTask;
        } catch(Exception ex) { WriteError(ex); }
    }
    void Reset()
    {
        if(!Ask("Сбросить бас, все полосы и усилитель на 0 дБ и включить автокомпенсацию? Громкость может измениться.")) return;
        Edit(m=>{m.Tone(0);m.Master=0;m.Auto=true;});
    }
    void Favorite()
    {
        if(settings.Favorite!=null && !Ask("Заменить сохранённый профиль «Мой звук»?")) return;
        Flush(); settings.Favorite=Mix.Copy();
        try { settings.Save(settings.Snapshot()); Refresh(); Notice("Профиль сохранён. Нажмите «Мой звук», чтобы вернуть эти настройки."); }
        catch(Exception ex) { Error(ex); }
    }
    void Recall()
    {
        var f=settings.Favorite;
        if(f==null) { Notice("Настройте звук и нажмите «Сохранить», чтобы создать свой профиль."); return; }
        Edit(m=> { m.Bands=(int[])f.Bands.Clone();m.Master=f.Master;m.Bass=f.Bass;m.Auto=f.Auto;m.Enabled=f.Enabled; });
    }
    void Export()
    {
        var dialog=new SaveFileDialog { Filter="Профиль Equalizer APO|*.txt",FileName="Sacred-Preset.txt",DefaultExt=".txt" };
        if(dialog.ShowDialog(this)!=true) return;
        try
        {
            if(apo!=null && string.Equals(Path.GetDirectoryName(dialog.FileName),apo.DirectoryPath,StringComparison.OrdinalIgnoreCase))
                throw new IOException("Для экспорта выберите папку вне настроек Equalizer APO.");
            File.WriteAllText(dialog.FileName,Mix.Profile());
        }
        catch(Exception ex) { Error(ex); }
    }
    void Error(Exception ex)
    {
        Mouse.Capture(null);
        Notice(ex.Message+(ex is UnauthorizedAccessException?"\n\nПроверьте права записи в папку config. Если доверяете сборке, попробуйте запустить Sacred Equalizer от имени администратора.":""));
    }
    void HideSheet()
    {
        if(sheet!=null) page.Children.Remove(sheet);
        sheet=null;
        foreach(UIElement el in page.Children) el.IsEnabled=true;
        connect.Focus();
    }
    bool installing;
    async void Install()
    {
        if(installing) return;
        if(!AudioSetup.Supported) {
            try { Process.Start(new ProcessStartInfo("https://sourceforge.net/projects/equalizerapo/files/1.4.2/") { UseShellExecute=true }); }
            catch(Exception ex) { Error(ex); }
            return;
        }
        installing=true;
        Setup();
        try { await Task.Run(AudioSetup.Install); }
        catch(System.ComponentModel.Win32Exception ex) when (ex.NativeErrorCode==1223) { }
        catch(Exception ex) { if(IsVisible) Error(ex); }
        finally { installing=false; if(IsVisible && sheet!=null) Setup(); }
    }
    void Setup()
    {
        Flush();
        if(sheet!=null) HideSheet();
        try { Scan(); Refresh(); } catch(Exception ex) { Error(ex); return; }
        foreach(UIElement el in page.Children) el.IsEnabled=false;
        var box=new Canvas { Width=560,Height=359 };
        sheet=Place(page,new Border { Background=Ink("#B5000000"), Child=new Border { Child=box,Width=562,Height=361,CornerRadius=new CornerRadius(10),Background=Ink("#15171C"),BorderBrush=Ink("#383E4A"),BorderThickness=new Thickness(1) } },0,0,page.Width,page.Height);
        Text(box,"Звук Windows",28,21,21,Light,true);
        ActionButton(box,"×",496,21,36,HideSheet).Focus();
        Text(box,installing?"Открыт мастер установки…":apo==null?AudioSetup.Supported?"Equalizer APO 1.4.2  ·  установщик уже в комплекте":"Установите Equalizer APO для вашей системы":linked?"Профиль подключён к Equalizer APO":"Equalizer APO найден",28,61,14,Blue,true);
        string instructions=apo==null ? "Для обработки всего звука Windows нужен системный компонент Equalizer APO. Мастер установки запросит права администратора.\n\nВ Device Selector выберите выход колонок. Перезагрузите компьютер, если потребуется, и вернитесь сюда для подключения профиля." :
            "Проверьте, что в Device Selector выбран выход для ваших колонок, а улучшения звука в Windows включены.\n\nДля проверки включите музыку и установите общее усиление −12 дБ. Звук должен стать тише.";
        var help=Text(box,instructions,28,98,14); help.Width=504; help.TextWrapping=TextWrapping.Wrap;
        var note=Text(box,linked ? "Закрытие приложения сохраняет эффект. Чтобы убрать его, отключите профиль. Статус показывает связь с файлом конфигурации." : "При подключении создаётся резервная копия config.txt. Другие фильтры APO продолжают действовать. Сначала убавьте громкость колонок.",28,230,13,Muted);
        note.Width=504; note.TextWrapping=TextWrapping.Wrap;
        if(installing) return;
        ActionButton(box,linked?"Отключить":"Проверить",28,302,124,()=>{
            if(!linked) { Setup(); return; }
            if(!Ask("Убрать подключение Sacred Equalizer из config.txt? Громкость может измениться.")) return;
            try { apo.Disconnect(); Scan(); Refresh(); HideSheet(); } catch(Exception ex) { Error(ex); }
        });
        ActionButton(box,linked?"Применить профиль":apo==null?AudioSetup.Supported?"Установить компонент":"Сайт Equalizer APO ↗":"Подключить",327,302,205,()=>{
            if(apo==null) { Install(); return; }
            if(!Approve(Mix,true)) return;
            try { settings.Save(settings.Snapshot()); apo.Connect(Mix.Profile()); Scan(); Refresh(); HideSheet(); }
            catch(Exception ex) { Error(ex); }
        },Blue,Base);
    }
}

using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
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
[assembly: AssemblyVersion("1.0.0.0")]
[assembly: AssemblyFileVersion("1.0.0.0")]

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
    readonly Ribbon ribbon = new();
    readonly Fader[] bands = new Fader[10];
    readonly Button[] tones = new Button[Mix.Names.Length];
    readonly DispatcherTimer timer = new() { Interval = TimeSpan.FromMilliseconds(125) };
    readonly Canvas page = new() { Width = 1000, Height = 792, Background = Ink("#F4F5F9") };
    readonly TextBlock status, gain;
    readonly Button power, protect, connect, favorite;
    readonly Border hero;
    Border sheet;
    Apo apo;
    bool linked, confirmed, failed;
    const string Blue = "#1769ED", Dark = "#1C2030", Muted = "#656B7F", Pale = "#E8EBF3";

    static T Place<T>(Canvas host, T element, double x, double y, double width = 0, double height = 0) where T : FrameworkElement
    {
        if(width>0) element.Width=width;
        if(height>0) element.Height=height;
        Canvas.SetLeft(element,x); Canvas.SetTop(element,y); host.Children.Add(element); return element;
    }
    static TextBlock Text(Canvas host,string text,double x,double y,double size=14,string color=Dark,bool bold=false)
    {
        return Place(host,new TextBlock { Text=text, FontSize=size, Foreground=Ink(color), FontWeight=bold ? FontWeights.SemiBold : FontWeights.Normal },x,y);
    }
    static ControlTemplate ButtonTemplate()
    {
        var round = new FrameworkElementFactory(typeof(Border));
        round.SetValue(Border.CornerRadiusProperty,new CornerRadius(13));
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
    static Button ActionButton(Canvas host,string title,double x,double y,double width,Action click,string bg=Pale,string fg=Dark,double height=36)
    {
        var btn = Place(host,new Button { Content=title, Template=Rounded, Foreground=Ink(fg),Background=Ink(bg),
            FontWeight=FontWeights.SemiBold, FontSize=14, Cursor=Cursors.Hand },x,y,width,height);
        btn.Click += (_,_) => click();
        return btn;
    }
    static void Highlight(Button btn, bool primary)
    {
        btn.Background=Ink(primary?Blue:Pale); btn.Foreground=Ink(primary?"#FFFFFF":Dark);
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
        var drag=Place(page,new Border { Background=Brushes.Transparent },0,0,1000,82);
        drag.MouseLeftButtonDown += (_,e) => { if (e.LeftButton == MouseButtonState.Pressed) DragMove(); };
        Place(page,new Mark { IsHitTestVisible=false },32,22,40,40);
        Text(page,Title,84,23,25,Dark,true).IsHitTestVisible=false;
        status=Text(page,"",334,31,14,Muted);
        status.Width=384; status.TextAlignment=TextAlignment.Right;
        connect=ActionButton(page,"Подключить",734,24,126,Setup,Blue,"#FFFFFF");
        ActionButton(page,"\uE921",884,22,40,()=>WindowState=WindowState.Minimized,"#00FFFFFF",Muted,40).FontFamily=new FontFamily("Segoe MDL2 Assets");
        ActionButton(page,"\uE8BB",932,22,40,Close,"#00FFFFFF",Muted,40).FontFamily=new FontFamily("Segoe MDL2 Assets");

        var face=new Canvas();
        hero=Place(page,new Border { Child=face,Background=Gradient("#111828","#19152C",15),CornerRadius=new CornerRadius(28) },32,84,936,254);
        Place(face,ribbon,212,0,512,254);
        Place(face,bass,28,14); Place(face,master,666,14);
        bass.Adjust += v=>Edit(m=>m.Bass=v);
        master.Adjust += v=>Edit(m=>m.Master=v);
        Text(page,"Пресеты",36,367,15,Muted,true);
        int tx=121;
        int[] widths = {87,116,101,79,83,100};
        for(int i=0;i<tones.Length;i++)
        {
            int id=i;
            tones[i]=ActionButton(page,Mix.Names[i],tx,360,widths[i],()=>Edit(m=>m.Tone(id)));
            tx+=widths[i]+8;
        }
        favorite=ActionButton(page,"Мой звук",tx,360,108,Recall);
        ActionButton(page,"Сохранить",tx+116,360,112,Favorite,"#DFEAFE",Blue).ToolTip="Записать текущие уровни в «Мой звук»";

        var panel=new Canvas();
        Place(page,new Border { Background=Brushes.White,CornerRadius=new CornerRadius(26),Child=panel },32,417,936,300);
        Text(panel,"Эквалайзер",26,17,22,Dark,true);
        Text(panel,"10 полос  ·  ±12 дБ",170,25,14,Muted);
        ActionButton(panel,"Сбросить всё",652,15,126,Reset,"#F1F4F9",Muted);
        power=ActionButton(panel,"",790,15,120,()=>Edit(m=>m.Enabled=!m.Enabled));
        power.ToolTip="Включить или обойти всю обработку Sacred Equalizer";
        foreach(int db in new[]{12,6,0,-6,-12})
        {
            double y=168-db*6;
            Text(panel,Signed(db),23,y-9,12,Muted);
            Place(panel,new Border { Background=Ink(db==0 ? "#D0D8E6":"#EEF0F5") },63,y,838,1);
        }
        string[] labels={"31","63","125","250","500","1 кГц","2 кГц","4 кГц","8 кГц","16 кГц"};
        for(int i=0;i<10;i++)
        {
            int id=i;
            var f = bands[i] = Place(panel,new Fader(labels[i]),63+i*84,74);
            f.Adjust += v=>Edit(m=>m.Bands[id]=v);
        }
        Text(panel,"Гц",23,258,13,Muted);
        protect=ActionButton(page,"",32,736,225,()=>Edit(m=>m.Auto=!m.Auto));
        protect.ToolTip="Снижает общий уровень на величину максимального подъёма частот с запасом 1 дБ. Усилитель прибавляется отдельно.";
        gain=Text(page,"",274,743,14,Muted);
        ActionButton(page,"Экспорт .txt",837,736,131,Export,"#00FFFFFF",Blue);
        timer.Tick += (_,_)=>Flush();
        Closing += (_,_)=> { if(timer.IsEnabled) Flush(); };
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
        bass.Value=Mix.Bass; master.Value=Mix.Master; ribbon.Set(Mix.Bass,Mix.Master);
        hero.Opacity=Mix.Enabled ? 1 : .59;
        for(int i=0;i<bands.Length;i++) bands[i].Value=Mix.Bands[i];
        bool saved = settings.Favorite?.Encode()==Mix.Encode();
        bool named=false;
        for(int i=0;i<tones.Length;i++) { bool same=Mix.Matches(i); named|=same; Highlight(tones[i],same); }
        Highlight(favorite,saved && !named);
        favorite.Opacity=settings.Favorite==null ? .55 : 1;
        power.Content=Mix.Enabled ? "●   Включён" : "○   Выключен";
        power.Background=Ink(Mix.Enabled?"#DCF7E9":Pale); power.Foreground=Ink(Mix.Enabled?"#09764A":Muted);
        protect.Content="Автокомпенсация: "+(Mix.Auto?"вкл.":"выкл.");
        protect.Foreground=Ink(Mix.Auto?Blue:Muted);
        gain.Text=Mix.Enabled ? "Предусиление: "+Signed(Mix.Preamp)+" дБ"+(Mix.Risk?"     •     Возможна перегрузка":"") : "Обработка выключена";
        gain.Foreground=Ink(Mix.Risk?"#BD4703":Muted);
        status.Text=failed ? "Профиль не синхронизирован" : linked ? "●  Профиль подключён к APO" : "Звук Windows пока не меняется";
        status.Foreground=Ink(failed ? "#BD4703" : linked ? "#08744D" : Muted);
        connect.Content=linked ? "Настройки" : "Подключить"; Highlight(connect,!linked || failed);
    }
    bool Ask(string message) => MessageBox.Show(this,message,Title,MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)==MessageBoxResult.Yes;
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
    void Flush()
    {
        timer.Stop();
        try
        {
            settings.Save();
            if(linked) { apo.Update(Mix.Profile()); failed=false; }
            Refresh();
        }
        catch(Exception ex) { failed=true; Refresh(); Error(ex); }
    }
    void Reset()
    {
        if(!Ask("Сбросить бас, все полосы и усилитель на 0 дБ и включить автокомпенсацию? Громкость может измениться.")) return;
        Edit(m=>{m.Tone(0);m.Master=0;m.Auto=true;});
    }
    void Favorite()
    {
        if(settings.Favorite!=null && !Ask("Заменить сохранённый профиль «Мой звук»?")) return;
        settings.Favorite=Mix.Copy();
        try { settings.Save(); Refresh(); MessageBox.Show(this,"Профиль сохранён. Нажмите «Мой звук», чтобы вернуть эти настройки.",Title); }
        catch(Exception ex) { Error(ex); }
    }
    void Recall()
    {
        var f=settings.Favorite;
        if(f==null) { MessageBox.Show(this,"Настройте звук и нажмите «Сохранить», чтобы создать свой профиль.",Title); return; }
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
        MessageBox.Show(this,ex.Message+(ex is UnauthorizedAccessException?"\n\nПроверьте права записи в папку config. Если доверяете сборке, попробуйте запустить Sacred Equalizer от имени администратора.":""),Title,MessageBoxButton.OK,MessageBoxImage.Warning);
    }
    void HideSheet()
    {
        if(sheet!=null) page.Children.Remove(sheet);
        sheet=null;
        foreach(UIElement el in page.Children) el.IsEnabled=true;
        connect.Focus();
    }
    void Setup()
    {
        if(timer.IsEnabled) Flush();
        if(sheet!=null) HideSheet();
        try { Scan(); Refresh(); } catch(Exception ex) { Error(ex); return; }
        foreach(UIElement el in page.Children) el.IsEnabled=false;
        var box=new Canvas { Width=610,Height=476 };
        sheet=Place(page,new Border { Background=Ink("#720A1024"), Child=new Border { Child=box,Width=610,Height=476,CornerRadius=new CornerRadius(26),Background=Brushes.White } },0,0,1000,792);
        Text(box,"Звук Windows",32,24,26,Dark,true);
        ActionButton(box,"×",536,24,42,HideSheet).Focus();
        Text(box,apo==null?"Equalizer APO не найден":linked?"Профиль подключён к Equalizer APO":"Equalizer APO найден",33,73,16,apo==null ? Muted:Blue,true);
        string instructions= "1.   Установите Equalizer APO с сайта проекта. В Device Selector\n      выберите выход ваших колонок. Микрофон не нужен.\n\n"+
            "2.   Перезагрузите Windows, если установщик попросит.\n      Оставьте улучшения звука устройства включёнными.\n\n"+
            "3.   Нажмите «Проверить», затем «Подключить». Для проверки\n      включите музыку и уменьшите усиление до −12 дБ.";
        Text(box,instructions,32,112,16);
        var note=Text(box,linked ? "Закрытие приложения сохраняет эффект. Чтобы убрать его, отключите профиль. Статус показывает связь с файлом конфигурации." : "Будет создана копия config.txt и добавлена строка Include. Другие фильтры APO продолжают действовать. Убавьте громкость до подключения.",33,310,14,Muted);
        note.Width=540; note.TextWrapping=TextWrapping.Wrap;
        ActionButton(box,"Скачать APO  ↗",32,405,143,()=>{
            try { Process.Start(new ProcessStartInfo("https://sourceforge.net/projects/equalizerapo/") { UseShellExecute=true }); }
            catch(Exception ex) { Error(ex); }
        });
        ActionButton(box,linked?"Отключить":"Проверить",189,405,124,()=>{
            if(!linked) { Setup(); return; }
            if(!Ask("Убрать подключение Sacred Equalizer из config.txt? Громкость может измениться.")) return;
            try { apo.Disconnect(); Scan(); Refresh(); HideSheet(); } catch(Exception ex) { Error(ex); }
        });
        ActionButton(box,linked?"Применить профиль":apo==null?"Закрыть":"Подключить",336,405,242,()=>{
            if(apo==null) { HideSheet(); return; }
            if(!Approve(Mix,true)) return;
            try { settings.Save(); apo.Connect(Mix.Profile()); Scan(); Refresh(); HideSheet(); }
            catch(Exception ex) { Error(ex); }
        },Blue,"#FFFFFF");
    }
}

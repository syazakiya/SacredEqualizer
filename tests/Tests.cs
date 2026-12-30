using System;
using System.IO;
using System.Linq;
using System.Globalization;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Controls;

namespace SacredEqualizer;

internal static class Tests
{
    static void Assert(bool ok, string message)
    {
        if (!ok) throw new Exception(message);
    }

    [STAThread]
    public static int Main()
    {
        try
        {
            CultureInfo.CurrentCulture = new CultureInfo("ru-RU");
            Program.RegisterAudio();
            TestMigration();
            Assert(MediaRemote.Priority("Spotify.exe",true)>MediaRemote.Priority("WebView.exe",true),"Media priority");
            PlayerTests.Run();
            if(Environment.GetEnvironmentVariable("SACRED_TEST_OUTPUT")=="1") {
                PlayerTests.SilentPlayback();
                Console.WriteLine("Silent playback, pause, seek and EOF passed");
            }
            Console.WriteLine("Audio DSP and WAV tests passed");
            SpectrumTests.Run();
            Console.WriteLine("FFT tests passed");
            var mix=new Mix();
            Assert(mix.Peak==0 && mix.Preamp==0,"Flat");
            for(int i=0;i<Mix.Names.Length;i++)
            {
                mix.Tone(i);
                Assert(mix.Matches(i),"Preset");
                for(int b=0;b<=24;b++)
                {
                    mix.Bass=b;
                    Assert(!mix.Risk && mix.GainAtBand(0)==b+mix.Bands[0] && mix.GainAtBand(9)==mix.Bands[9],"Compensation");
                    Assert(mix.Encode()==Mix.Decode(mix.Encode()).Encode(),"Round trip");
                }
            }
            mix.Tone(0);mix.Master=24;
            Assert(mix.Risk && mix.Preamp==24,"Amplifier");
            mix.Enabled=false;
            Assert(!mix.Risk,"Bypass");
            mix.Enabled=true;mix.Master=0;mix.Bass=24;mix.Auto=false;
            Assert(mix.Risk && mix.GainAtBand(0)==24,"Bass boost");
            Console.WriteLine("EQ tests passed");
            var app = new Application();
            TestSaveButton();
            TestVolumeCancel();
            TestWarningPreference();
            Icon();
            var window=new Studio(true);
            Assert(Art.Accent==Art.Themes[Art.Pink],"Default pink accent");
            var view=(Canvas)window.Preview;
            var surface=view.Children.OfType<Canvas>().First();
            var face=(Canvas)surface.Children.OfType<Border>().First(b=>b.Child is Canvas).Child;
            var dials=face.Children.OfType<Fader>().ToArray();
            Assert(dials[0].Drag(0,50,false)==10 && dials[1].Drag(0,-37.5,false)==-10,"Normal drag");
            Assert(dials[0].Drag(0,36,true)==3 && dials[1].Drag(0,1000,false)==24,"Precision and clamping");
            var spectrum=face.Children.OfType<Analyzer>().Single();
            var demo=new float[]{.32f,.64f,.82f,.74f,.46f,.42f,.55f,.7f,.92f,.79f,.6f,.47f,.37f,.42f,.56f,.54f,.69f,.38f,.22f,.34f,.43f,.52f,.77f,.7f,.47f,.26f,.52f,.44f,.37f,.45f,.64f,.69f,.78f,.51f,.45f,.73f,.61f,.36f,.32f,.4f};
            spectrum.Source=()=>demo;
            for(int frame=0;frame<5;frame++) spectrum.Tick();
            Capture(view,"preview.png");
            spectrum.SetDots(true);
            Capture(view,"bin/Tests/dots.png");
            spectrum.SetDots(false);
            var power=surface.Children.OfType<Button>().Single(b=>(string)b.ToolTip=="Выключить обработку");
            var sections=surface.Children.OfType<Border>().Where(b=>b.Child is Canvas).ToArray();
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(sections.All(b=>b.Opacity==1),"No gain change before accepting");
            Capture(view,"bin/Tests/volume.png");
            ClickPrompt(view,"Разрешить до выхода");
            Assert(sections.Length==2 && sections.All(b=>b.Opacity<.5) && power.Opacity==1,"Bypass dims EQ panels only");
            Capture(view,"bin/Tests/bypass.png");
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(sections.All(b=>b.Opacity==1),"Restore EQ brightness");
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(surface.IsEnabled && sections.All(b=>b.Opacity<.5),"Repeated jumps share session approval");
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var presetsButton=surface.Children.OfType<Button>().Single(b=>b.Content.ToString().StartsWith("Пресеты"));
            presetsButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var presets=view.Children.OfType<Canvas>().ElementAt(1);
            Assert(presets.Visibility==Visibility.Visible && view.Children.OfType<Canvas>().Last().Visibility==Visibility.Collapsed,"Separate preset drawer");
            Assert(presets.Children.OfType<TextBlock>().Count(t=>t.Text=="✓" && t.Visibility==Visibility.Visible)==1,"Selected preset");
            Capture(view,"bin/Tests/presets.png");
            window.ShowDrawer(false);
            window.ShowDrawer(true);
            Assert(presets.Visibility==Visibility.Collapsed,"Settings hide presets");
            Capture(view,"bin/Tests/setup.png");
            var drawer=view.Children.OfType<Canvas>().Last();
            foreach(string tip in new[]{"Медленно","Сиреневый","Быстро"})
                drawer.Children.OfType<Button>().Single(b=>b.Content.ToString()==tip || (string)b.ToolTip==tip).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(Art.Accent==Art.Themes[2] && dials[0].Speed==2,"Appearance controls");
            window.ShowDrawer(false);
            window.Close();
            Console.WriteLine("WPF smoke test passed");
            return 0;
        }
        catch(Exception ex) { Console.Error.WriteLine(ex); return 1; }
    }
    static void ClickPrompt(Canvas view,string label)
    {
        var dialog=(Canvas)((Border)((Border)view.Children[view.Children.Count-1]).Child).Child;
        dialog.Children.OfType<Button>().Single(b=>(string)b.Content==label).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
    }
    static void TestVolumeCancel()
    {
        var settings=new Settings();
        var window=new Studio(true,settings);
        var view=(Canvas)window.Preview;
        var surface=(Canvas)view.Children[0];
        var power=surface.Children.OfType<Button>().Single(b=>(string)b.ToolTip=="Выключить обработку");
        int count=view.Children.Count;
        void Click(Button b)=>b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Click(power); ClickPrompt(view,"Отмена");
        Assert(settings.Current.Enabled && view.Children.Count==count,"Cancel keeps current mix");
        Click(power);
        var drawer=view.Children.OfType<Canvas>().Last();
        Assert(settings.Current.Enabled && drawer.Visibility==Visibility.Visible && view.Children.Count==count,"Do not prompt twice after cancellation");
        Click(drawer.Children.OfType<Button>().Single(b=>(string)b.Content=="Разрешить усиление до выхода"));
        window.ShowDrawer(false); Click(power);
        Assert(!settings.Current.Enabled && view.Children.Count==count,"Grant from settings");
        window.Close();
        Console.WriteLine("Volume cancellation and session override passed");
    }
    static void TestWarningPreference()
    {
        string file=Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")+".txt");
        try {
            File.WriteAllText(file,new Settings().Current.Encode()+"\r\n\r\n3,1,1,0");
            var prefs=new Settings(file); prefs.Load();
            Assert(prefs.VolumeWarnings,"Older settings keep warnings enabled");
            for(int pass=0;pass<2;pass++) {
                var window=new Studio(true,prefs);
                var view=(Canvas)window.Preview;
                var surface=(Canvas)view.Children[0];
                var drawer=view.Children.OfType<Canvas>().Last();
                window.ShowDrawer(true);
                var toggle=drawer.Children.OfType<Button>().Single(b=>b.Content.ToString().StartsWith("Предупреждения о громкости:"));
                toggle.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                window.ShowDrawer(false);
                window.Close();
                prefs=new Settings(file); prefs.Load();
                Assert(prefs.VolumeWarnings==(pass==1),"Remember warning preference across sessions");
                var reopened=new Studio(true,prefs);
                surface=(Canvas)((Canvas)reopened.Preview).Children[0];
                var power=surface.Children.OfType<Button>().Single(b=>(string)b.ToolTip=="Выключить обработку");
                power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Assert(prefs.Current.Enabled==prefs.VolumeWarnings,"Only apply the jump immediately when warnings are off");
                reopened.Close();
                prefs.Load();
            }
            Console.WriteLine("Persistent volume warnings off/on passed");
        } finally { File.Delete(file); }
    }
    static void TestMigration()
    {
        var folder=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            var legacy=Path.Combine(folder.FullName,"settings.txt");
            var profile=Path.Combine(folder.FullName,"SacredEqualizer.txt");
            var mix=new Mix(); mix.Tone(1); mix.Bass=5; mix.Bands[0]=12;
            var original=LinkedProfile.Format(mix,false);
            File.WriteAllText(profile,original);
            File.WriteAllText(Path.Combine(folder.FullName,"config.txt"),"# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt");
            mix.Bass=9; File.WriteAllText(legacy,mix.Encode());
            var link=LinkedProfile.Open(folder.FullName,legacy);
            Assert(link.Current.Bass==5 && link.Current.Preamp==-18 && File.ReadAllText(profile)==original,"Preserve live levels");
            link.Apply(mix);
            Assert(LinkedProfile.Open(folder.FullName,legacy).Current.Bass==9,"System profile round trip");
            File.WriteAllText(profile,"# external");
            try { link.Apply(new Mix()); throw new Exception("External edit lost"); } catch(IOException) { }
            Assert(File.ReadAllText(profile)=="# external","Conflict protection");
        } finally { folder.Delete(true); }
    }
    static void TestSaveButton()
    {
        string file=Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")+".txt");
        var window=new Studio(true,new Settings(file));
        try {
            window.ShowDrawer(true,true);
            var drawer=((Canvas)window.Preview).Children.OfType<Canvas>().ElementAt(1);
            Button Find(string title)=>drawer.Children.OfType<Button>().Single(b=>b.Content.ToString()==title);
            void Click(Button b)=>b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var button=Find("Сохранить");
            Click(button);
            var loaded=new Settings(file); loaded.Load();
            Assert(loaded.Favorite.Matches(1) && (string)button.Content=="Сохранено","Save and reload");
            Click(Find("Глубина")); Click(button);
            loaded.Load();
            Assert(loaded.Favorite.Matches(1) && (string)button.Content=="Заменить?","Protect old favorite");
            Click(button); loaded.Load();
            Assert(loaded.Favorite.Matches(2) && drawer.Visibility==Visibility.Visible && window.WindowState==WindowState.Normal,"Save in place");
            Console.WriteLine("Preset save, confirmation and reload passed");
        } finally { window.Close(); File.Delete(file); }
    }
    static void Capture(FrameworkElement view,string path)
    {
        var size=new Size(view.Width,view.Height);
        view.Measure(size); view.Arrange(new Rect(size)); view.UpdateLayout();
        File.WriteAllBytes(path,Png(view,(int)view.Width,(int)view.Height));
    }
    static byte[] Png(Visual visual,int width,int height)
    {
        var bmp=new RenderTargetBitmap(width,height,96,96,PixelFormats.Pbgra32);
        bmp.Render(visual);
        var png=new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bmp));
        using var stream=new MemoryStream(); png.Save(stream); return stream.ToArray();
    }
    static void Icon()
    {
        int[] sizes={16,24,32,48,64,128,256};
        using var file=new BinaryWriter(File.Create("app.ico"));
        file.Write((short)0);file.Write((short)1);file.Write((short)sizes.Length);
        int offset=6+16*sizes.Length;
        foreach(int size in sizes)
        {
            var art=new DrawingVisual();
            using(var dc=art.RenderOpen()) { dc.PushTransform(new ScaleTransform(size/64.0,size/64.0)); Art.Logo(dc,size<=24); dc.Pop(); }
            var data=Png(art,size,size);
            File.WriteAllBytes($"bin/Tests/icon-{size}.png",data);
            file.Write((byte)size); file.Write((byte)size); file.Write((short)0);
            file.Write((short)1); file.Write((short)32); file.Write(data.Length); file.Write(offset);
            long pos=file.BaseStream.Position; file.BaseStream.Position=offset; file.Write(data);
            file.BaseStream.Position=pos; offset+=data.Length;
        }
    }
}

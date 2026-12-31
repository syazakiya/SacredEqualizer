using System;
using System.IO;
using System.Linq;
using System.Globalization;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Controls;
using System.Windows.Threading;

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
            TestSystemBypass();
            TestZeroMaster();
            TestSafeFallback();
            TestMediaAndRecovery();
            TestFileLocks();
            TestVersions();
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
            Assert(Mix.Names.SequenceEqual(new[]{"Стандарт","Усиленный бас","Сильный бас","Удар","Вокал","Электро"}),"Preset order");
            Assert(mix.Peak==0 && mix.Preamp==0,"Flat");
            for(int i=0;i<Mix.Names.Length;i++)
            {
                mix.Tone(i);
                Assert(mix.Matches(i),"Preset");
                if(i<3) Assert(mix.Bass==6*i && mix.Master==0,"Bass preset levels");
                for(int b=0;b<=24;b++)
                {
                    mix.Bass=b;
                    Assert(!mix.Risk && mix.GainAtBand(0)>=mix.Bands[0] && mix.GainAtBand(9)==mix.Bands[9],"Compensation");
                    Assert(mix.Encode()==Mix.Decode(mix.Encode()).Encode(),"Round trip");
                }
            }
            mix.Tone(0);mix.Master=24;
            Assert(mix.Risk && mix.Preamp==24,"Amplifier");
            mix.Enabled=false;
            Assert(!mix.Risk,"Bypass");
            mix.Enabled=true;mix.Master=0;mix.Bass=24;mix.Auto=false;
            Assert(mix.Risk && mix.GainAtBand(1)==24,"Bass boost");
            for(int bass=0;bass<=24;bass++) {
                var sweep=new Mix { Bass=bass };
                for(int band=0;band<3;band++) {
                    double previous=double.NegativeInfinity;
                    for(int level=-12;level<=12;level++) {
                        sweep.Bands[band]=level;
                        double gain=sweep.GainAtBand(band);
                        Assert(gain>=previous && sweep.SystemPreamp+sweep.Peak<=0,"Bass and manual fader interaction");
                        previous=gain;
                    }
                }
            }
            Console.WriteLine("EQ tests passed");
            var app = new Application();
            TestBassWriteCancellation();
            TestSystemDrive();
            foreach(var weight in new[]{FontWeights.Normal,FontWeights.SemiBold}) {
                var typeface=new Typeface(Art.InterfaceFont,FontStyles.Normal,weight,FontStretches.Normal);
                Assert(typeface.TryGetGlyphTypeface(out var font) && font.FontUri.Scheme=="pack" &&
                    font.FamilyNames.Values.Any(name=>name.StartsWith("Onest")) && font.Weight==weight &&
                    font.CharacterToGlyphMap.ContainsKey('Я'),"Embedded Onest "+weight);
            }
            Console.WriteLine("Onest Regular and SemiBold embedded with Cyrillic");
            TestLanguages();
            TestVisualizer();
            TestDrag();
            TestSaveButton();
            TestVolumeCancel();
            TestWarningPreference();
            Icon();
            var window=new Studio(true,new Settings { Locale="ru" });
            Assert(Art.Accent==Art.Themes[Art.Pink],"Default pink accent");
            var view=(Canvas)window.Preview;
            var surface=view.Children.OfType<Canvas>().First();
            var face=EqPanels(surface).First();
            var dials=face.Children.OfType<Fader>().ToArray();
            Assert(dials[0].Drag(0,50,false)==10 && dials[1].Drag(0,-37.5,false)==0,"Master floor");
            Assert(dials[0].Drag(0,36,true)==3 && dials[1].Drag(0,1000,false)==48 && dials[1].Drag(48,-37.5,false)==38,"Precision and clamping");
            var spectrum=face.Children.OfType<Analyzer>().Single();
            var demo=new float[]{.32f,.64f,.82f,.74f,.46f,.42f,.55f,.7f,.92f,.79f,.6f,.47f,.37f,.42f,.56f,.54f,.69f,.38f,.22f,.34f,.43f,.52f,.77f,.7f,.47f,.26f,.52f,.44f,.37f,.45f,.64f,.69f,.78f,.51f,.45f,.73f,.61f,.36f,.32f,.4f};
            spectrum.Source=()=>demo;
            for(int frame=0;frame<5;frame++) spectrum.Tick();
            Capture(view,"bin/Tests/main-ru.png");
            var loader=view.Children.OfType<LoadingWave>().Single();
            Assert(!loader.Active,"Preview has no startup overlay");
            window.BeginLoading();
            Capture(view,"bin/Tests/loading-ru.png");
            Assert(loader.Active && loader.Animating==SystemParameters.ClientAreaAnimation,"Loading wave respects motion setting");
            var center=loader.Child.TranslatePoint(new Point(loader.Child.RenderSize.Width/2,loader.Child.RenderSize.Height/2),view);
            Assert(center==new Point(view.Width/2,view.Height/2),"Loading waveform centered");
            loader.Animate(false);
            Assert(!loader.Animating && loader.Active,"No background clock while minimized");
            loader.Animate(true);
            window.EndLoading();
            Assert(!loader.Active && !loader.Animating,"Loading layer and clock released");
            spectrum.SetDots(true);
            Capture(view,"bin/Tests/dots.png");
            spectrum.SetDots(false);
            var power=surface.Children.OfType<Button>().Single(b=>(string)b.ToolTip=="Выключить обработку");
            var sections=EqPanels(surface).Select(c=>(Border)c.Parent).ToArray();
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(sections.All(b=>b.Opacity==1),"No gain change before accepting");
            Capture(view,"bin/Tests/volume.png");
            ClickPrompt(view,"Применить");
            Assert(sections.Length==2 && sections.All(b=>b.Opacity<.5) && power.Opacity==1,"Bypass dims EQ panels only");
            Capture(view,"bin/Tests/bypass.png");
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(sections.All(b=>b.Opacity==1),"Restore EQ brightness");
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(!surface.IsEnabled && sections.All(b=>b.Opacity==1),"Large frequency jumps require separate consent");
            ClickPrompt(view,"Применить");
            Assert(surface.IsEnabled && sections.All(b=>b.Opacity<.5),"Confirmed bypass");
            power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var presetsButton=surface.Children.OfType<Button>().Single(b=>b.Content.ToString().StartsWith("Пресеты"));
            presetsButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var presets=Panel(view,"Пресеты");
            Assert(presets.Visibility==Visibility.Visible && view.Children.OfType<Canvas>().Last().Visibility==Visibility.Collapsed,"Separate preset drawer");
            Assert(presets.Children.OfType<TextBlock>().Count(t=>t.Text=="✓" && t.Visibility==Visibility.Visible)==1,"Selected preset");
            Capture(view,"bin/Tests/presets.png");
            window.ShowDrawer(false);
            window.ShowDrawer(true);
            Assert(presets.Visibility==Visibility.Collapsed,"Settings hide presets");
            Capture(view,"bin/Tests/setup.png");
            var drawer=view.Children.OfType<Canvas>().Last();
            drawer.Children.OfType<Button>().Single(b=>b.Content.ToString().StartsWith("О приложении")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var about=Panel(view,"О приложении");
            Assert(about.Visibility==Visibility.Visible && drawer.Visibility==Visibility.Collapsed,"About opens from settings");
            window.ShowUpdateResult(Updates.Current);
            Capture(view,"bin/Tests/about.png");
            window.ShowDrawer(false);
            var banner=surface.Children.OfType<Border>().Single(b=>b.Width==486);
            Assert(banner.Visibility==Visibility.Collapsed,"Same version should not notify");
            window.ShowUpdateResult(new Version(Updates.Current.Major,Updates.Current.Minor,Updates.Current.Build+1));
            Assert(banner.Visibility==Visibility.Visible,"New release notification");
            Capture(view,"bin/Tests/update.png");
            ((Canvas)banner.Child).Children.OfType<Button>().Single(b=>(string)b.Content=="Позже").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Assert(banner.Visibility==Visibility.Collapsed,"Dismiss update notice");
            window.ShowDrawer(true);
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
    static Canvas Panel(Canvas view,string title)=>view.Children.OfType<Canvas>().Single(c=>c.Children.OfType<TextBlock>().Any(t=>t.Text==title));
    static Canvas[] EqPanels(Canvas surface)=>surface.Children.OfType<Border>().Select(b=>b.Child).OfType<Canvas>().Where(c=>c.Children.OfType<Fader>().Any()).ToArray();
    static void TestLanguages()
    {
        string file=Path.Combine(Path.GetTempPath(),Guid.NewGuid()+".txt");
        var prefs=new Settings(file);
        var window=new Studio(true,prefs);
        try {
            var view=(Canvas)window.Preview;
            var surface=(Canvas)view.Children[0];
            var drawer=Panel(view,"Settings");
            Assert(Lang.Code=="en" && prefs.Locale=="en","Default language");
            var screen=EqPanels(surface).First().Children.OfType<Analyzer>().Single();
            var demo=Enumerable.Range(0,40).Select(i=>(float)(.53+.19*Math.Sin(i*.86)+.12*Math.Cos(i*1.91)+.10*Math.Sin(i*.34))).ToArray();
            screen.Source=()=>demo;
            for(int i=0;i<6;i++) screen.Tick();
            Capture(view,"preview.png");
            window.ShowDrawer(true);
            foreach(int i in new[]{0,2,3,4,5,1}) {
                var pick=drawer.Children.OfType<Button>().Single(b=>b.Content.ToString().StartsWith(Lang.T("Язык")+" "));
                pick.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                var languages=Panel(view,Lang.T("Язык"));
                if(i==0) Capture(view,"bin/Tests/languages.png");
                languages.Children.OfType<Button>().Single(b=>(string)b.Content==Lang.Names[i]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Assert(Lang.Code==Lang.Codes[i] && drawer.Visibility==Visibility.Visible,"Switch language in place");
                prefs.Save(prefs.Snapshot());
                var saved=new Settings(file); saved.Load();
                Assert(saved.Locale==Lang.Codes[i],"Persist language");
                Capture(view,"bin/Tests/settings-"+Lang.Code+".png");
                window.ShowDrawer(true,true);
                var presets=Panel(view,Lang.T("Пресеты"));
                Assert(presets.Children.OfType<Button>().Any(b=>(string)b.Content==Lang.T("Сильный бас")),"Localized preset");
                Capture(view,"bin/Tests/presets-"+Lang.Code+".png");
                window.ShowDrawer(true,showAbout:true);
                window.ShowUpdateResult(Updates.Current);
                Capture(view,"bin/Tests/about-"+Lang.Code+".png");
                window.ShowDrawer(true);
            }
            Console.WriteLine("All six languages switched and persisted");
        } finally { window.Close(); File.Delete(file); }
    }
    static void TestVersions()
    {
        Version Parse(string tag,string draft="false",string preview="false") {
            var json=$"{{\"tag_name\":\"{tag}\",\"draft\":{draft},\"prerelease\":{preview}}}";
            using var stream=new MemoryStream(System.Text.Encoding.UTF8.GetBytes(json));
            return Updates.Parse(stream);
        }
        Assert(Parse("v2.1.10")>Parse("2.1.9"),"Numeric release order");
        foreach(var item in new[]{("v3.0.0","true","false"),("v3.0.0","false","true"),("v3.0.0-beta","false","false")}) {
            try { Parse(item.Item1,item.Item2,item.Item3); throw new Exception("Unexpected release accepted"); }
            catch(InvalidDataException) { }
        }
        try {
            Updates.Verify(new Updates.Asset { Size=1,Digest="sha256:"+new string('0',64) },new byte[]{42});
            throw new Exception("Bad update digest accepted");
        } catch(InvalidDataException) { }
        if(Environment.GetEnvironmentVariable("SACRED_TEST_RELEASE")=="1") {
            var token=System.Threading.CancellationToken.None;
            var latest=Updates.Latest(token).GetAwaiter().GetResult();
            var bytes=Updates.Download(latest,token).GetAwaiter().GetResult();
            var scratch=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
            try {
                string path=Path.Combine(scratch.FullName,"SacredEqualizer.exe");
                File.WriteAllText(path,"original");
                try { Updates.Swap(path,latest,bytes,()=>throw new InvalidOperationException("Simulated launch failure")); }
                catch(InvalidOperationException) { }
                Assert(File.ReadAllText(path)=="original","Restore previous file");
                Updates.Swap(path,latest,bytes,()=>Assert(File.ReadAllBytes(path).SequenceEqual(bytes),"Verify replacement"));
                Console.WriteLine("GitHub download, verification, replacement and rollback passed: "+latest);
            } finally { scratch.Delete(true); }
        }
    }
    static void ClickPrompt(Canvas view,string label)
    {
        var dialog=(Canvas)((Border)((Border)view.Children[view.Children.Count-1]).Child).Child;
        dialog.Children.OfType<Button>().Single(b=>(string)b.Content==label).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
    }
    static void TestVolumeCancel()
    {
        var settings=new Settings { Locale="ru", Current=new Mix { Bass=6 } };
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
            File.WriteAllText(file,new Mix { Bass=6 }.Encode()+"\r\n\r\n3,1,1,0");
            var prefs=new Settings(file); prefs.Load();
            Assert(prefs.VolumeWarnings,"Older settings keep warnings enabled");
            for(int pass=0;pass<2;pass++) {
                var window=new Studio(true,prefs);
                var view=(Canvas)window.Preview;
                var surface=(Canvas)view.Children[0];
                var drawer=view.Children.OfType<Canvas>().Last();
                window.ShowDrawer(true);
                var toggle=drawer.Children.OfType<Button>().Single(b=>b.Content.ToString().StartsWith(Lang.T("Предупреждения о громкости: ")));
                toggle.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                window.ShowDrawer(false);
                window.Close();
                prefs=new Settings(file); prefs.Load();
                Assert(prefs.VolumeWarnings==(pass==1),"Remember warning preference across sessions");
                var reopened=new Studio(true,prefs);
                surface=(Canvas)((Canvas)reopened.Preview).Children[0];
                var power=surface.Children.OfType<Button>().Single(b=>(string)b.ToolTip==Lang.T("Выключить обработку"));
                power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Assert(prefs.Current.Enabled==prefs.VolumeWarnings,"Only apply the jump immediately when warnings are off");
                reopened.Close();
                prefs.Load();
                prefs.Current=Mix.Decode("1,1,24,48,12,4,2,-1,-2,-1,0,1,2,1");
                var loud=new Studio(true,prefs);
                var root=(Canvas)loud.Preview;
                var controls=(Canvas)root.Children[0];
                bool started=false;
                loud.ConfirmPlayback(()=>started=true);
                Assert(started==!prefs.VolumeWarnings,"Playback honors saved warning preference");
                if(prefs.VolumeWarnings) ClickPrompt(root,Lang.T("Отмена"));
                if(!prefs.VolumeWarnings) {
                    var panels=EqPanels(controls);
                    var master=panels[0].Children.OfType<Fader>().Last();
                    master.Set(0);
                    master.BeginDrag();
                    for(int px=1;px<=180;px++) master.MoveDrag(new Point(0,-px),false);
                    Assert(prefs.Current.Master==0,"Preview a full drag without applying intermediate boosts");
                    master.EndDrag(true);
                    Assert(prefs.Current.Master==48 && controls.IsEnabled,"One upward drag with warnings off reaches +48");
                    controls.Children.OfType<Button>().Single(b=>(string)b.ToolTip==Lang.T("Выключить обработку")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    master.Set(48);
                    controls.Children.OfType<Button>().Single(b=>(string)b.ToolTip==Lang.T("Включить обработку")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    Assert(prefs.Current.Master==0 && prefs.Current.Enabled,"No hidden boost after bypass");
                    for(int j=0;j<40;j++) master.Scroll(120);
                    Assert(prefs.Current.Master==40,"A continuous wheel gesture passes +6 without a pause");
                    master.Scroll(1200);
                    Assert(prefs.Current.Master==48,"Long wheel gesture stops at +48");
                    master.Scroll(-60); master.Scroll(-60);
                    Assert(prefs.Current.Master==47,"High-resolution wheel deltas accumulate correctly");
                    master.Set(0);
                    var band=panels[1].Children.OfType<Fader>().ElementAt(4);
                    band.Set(-12); band.Set(12);
                    Assert(prefs.Current.Bands[4]==12 && controls.IsEnabled,"No prompt for a large band change");
                    controls.Children.OfType<Button>().Single(b=>(string)b.ToolTip==Lang.T("Выключить обработку")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    Assert(!prefs.Current.Enabled && controls.IsEnabled,"Bypass a large boost with warnings disabled");
                }
                loud.Close();
                prefs.Load();
            }
            Console.WriteLine("Persistent volume warnings off/on passed");
        } finally { File.Delete(file); }
    }
    static void TestDrag()
    {
        var prefs=new Settings { Locale="ru",VolumeWarnings=true };
        var studio=new Studio(true,prefs);
        var root=(Canvas)studio.Preview;
        var sections=EqPanels((Canvas)root.Children[0]);
        var dial=sections[0].Children.OfType<Fader>().Last();
        var band=sections[1].Children.OfType<Fader>().ElementAt(4);
        band.Set(-12); band.Set(0);
        Assert(prefs.Current.Bands[4]==-12,"Confirm a 12 dB rise with unchanged preamp");
        ClickPrompt(root,"Отмена");
        dial.Set(-24);
        Assert(prefs.Current.Master==0,"Master ignores negative inputs");
        dial.BeginDrag(); dial.MoveDrag(new Point(240,1),false); dial.EndDrag(true);
        Assert(prefs.Current.Master==0,"Confirm large boost with warnings enabled");
        ClickPrompt(root,"Отмена");
        Assert(prefs.Current.Master==0,"Cancel large boost");
        dial.Set(100); ClickPrompt(root,"Применить");
        Assert(prefs.Current.Master==48,"Confirmed gesture reaches the selected level");
        dial.Set(0); Assert(prefs.Current.Master==0,"Immediate master reset");
        studio.Close();
        var master=new Fader("Усиление",true);
        foreach(var f in new[]{new Fader("Бас",true,true),master,new Fader("31")}) {
            int writes=0,applied=0;
            f.SetLevel(0,false);
            f.Adjust+=v=>{ writes++; applied=v; f.SetLevel(v,false); };
            f.BeginDrag();
            for(int i=0;i<100;i++) f.Set(i%11);
            f.Set(8);
            Assert(writes==0,"No intermediate profile changes");
            f.EndDrag(true);
            Assert(writes==1 && applied==8,"One change on release");
            f.BeginDrag(); f.Set(2); f.EndDrag(false);
            f.BeginDrag(); f.Set(0); f.Set(applied); f.EndDrag(true);
            Assert(writes==1,"Cancelled and unchanged gestures");
        }
        foreach(int speed in new[]{0,1,2}) {
            var dialTest=new Fader("Общее усиление",true){Speed=speed};
            int writes=0,level=0;
            dialTest.SetLevel(0,false);
            dialTest.Adjust+=v=>{ writes++; level=v; dialTest.SetLevel(v,false); };
            double full=speed==0?288:speed==1?180:108;
            dialTest.BeginDrag();
            dialTest.MoveDrag(new Point(1,-1),false);
            for(int j=1;j<=48;j++) dialTest.MoveDrag(new Point(full*j/48,0),false);
            Assert(writes==0,"Horizontal gesture stays in preview");
            dialTest.EndDrag(true);
            Assert(level==48 && writes==1,"One horizontal gesture reaches max at every speed");
            dialTest.BeginDrag(); dialTest.MoveDrag(new Point(-full,0),false); dialTest.EndDrag(true);
            Assert(level==0 && writes==2,"Left drag to zero");
            dialTest.BeginDrag(); dialTest.MoveDrag(new Point(0,-full),false); dialTest.EndDrag(true);
            Assert(level==48 && writes==3,"One upward drag reaches max at every speed");
            dialTest.BeginDrag(); dialTest.MoveDrag(new Point(0,full),false); dialTest.EndDrag(true);
            Assert(level==0 && writes==4,"Down drag to zero");
            dialTest.BeginDrag(); dialTest.MoveDrag(new Point(24,0),true); dialTest.MoveDrag(new Point(120,80),true); dialTest.EndDrag(true);
            Assert(level==10 && writes==5,"Fine horizontal control ignores vertical noise");
            dialTest.BeginDrag(); dialTest.MoveDrag(new Point(0,-full),false); dialTest.EndDrag(false);
            Assert(level==10 && writes==5,"Cancel a full-range drag");
        }
        Console.WriteLine("Drag commit tests passed");
    }
    static void TestVisualizer()
    {
        string file=Path.Combine(Path.GetTempPath(),Guid.NewGuid()+".txt");
        try {
            foreach(bool dots in new[]{false,true}) {
                var prefs=new Settings(file){Dots=dots,Live=true};
                prefs.Save(prefs.Snapshot());
                prefs=new Settings(file); prefs.Load();
                var studio=new Studio(true,prefs);
                var root=(Canvas)studio.Preview;
                var surface=(Canvas)root.Children[0];
                var face=EqPanels(surface).First();
                var analyzer=face.Children.OfType<Analyzer>().Single();
                Assert(analyzer.Live && analyzer.Dots==dots,"Restore spectrum style");
                Capture(root,dots?"bin/Tests/silent-dots.png":"bin/Tests/silent-neon.png");
                var idle=Png(analyzer,600,164);
                analyzer.Source=()=>Enumerable.Repeat(.7f,SpectrumSource.Count).ToArray();
                analyzer.Tick(); root.UpdateLayout();
                Assert(!idle.SequenceEqual(Png(analyzer,600,164)),"Spectrum responds to signal");
                analyzer.Source=null;
                for(int tick=0;tick<100;tick++) analyzer.Tick();
                root.UpdateLayout();
                Assert(idle.SequenceEqual(Png(analyzer,600,164)),"Silence restores idle spectrum");
                analyzer.SetLive(false); root.UpdateLayout();
                Assert(!idle.SequenceEqual(Png(analyzer,600,164)),"Manual graph is distinct from idle spectrum");
                studio.Close();
            }
        } finally { File.Delete(file); }
        Console.WriteLine("Visualizer restart and silence tests passed");
    }
    static void TestFileLocks()
    {
        var dir=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            string profile=Path.Combine(dir.FullName,"SacredEqualizer.txt");
            string local=Path.Combine(dir.FullName,"player.txt");
            File.WriteAllText(Path.Combine(dir.FullName,"config.txt"),"# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt");
            File.WriteAllText(profile,LinkedProfile.Format(new Mix()));
            var link=LinkedProfile.Open(dir.FullName,local);
            using(var reader=File.OpenRead(profile)) {
                var release=System.Threading.Tasks.Task.Delay(85).ContinueWith(_=>reader.Dispose());
                link.Apply(new Mix { Bass=6 });
                release.GetAwaiter().GetResult();
            }
            Assert(LinkedProfile.Open(dir.FullName,local).Current.Bass==6,"Profile retry after sharing violation");
            using(var reader=File.OpenRead(profile)) {
                var release=System.Threading.Tasks.Task.Delay(1100).ContinueWith(_=>reader.Dispose());
                var pending=link.Current.Copy(); pending.Bass=8;
                link.BypassAsync(pending).GetAwaiter().GetResult();
                release.GetAwaiter().GetResult();
            }
            var reopened=LinkedProfile.Open(dir.FullName,local);
            Assert(!reopened.Current.Enabled && reopened.Current.Bass==8 && File.ReadAllLines(profile).All(l=>l.StartsWith("#")),"Exit retries a persistent lock without losing the latest edit");
            var prefs=new Settings(local);
            prefs.Save(prefs.Snapshot());
            var original=File.ReadAllText(local);
            using(var reader=File.OpenRead(local)) {
                try { prefs.Save("blocked"); throw new Exception("Expected a file lock"); }
                catch(IOException ex) { Assert(ex.Message.Contains("player.txt"),"Identify locked file"); }
            }
            Assert(original==File.ReadAllText(local) && dir.GetFiles("*.tmp").Length==0,"Keep locked original and clean temp files");
        } finally { dir.Delete(true); }
        Console.WriteLine("Transient and persistent file locks passed");
    }
    static void TestBassWriteCancellation()
    {
        var dir=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            string folder=dir.CreateSubdirectory("config").FullName;
            string config=Path.Combine(folder,"config.txt"), profile=Path.Combine(folder,"SacredEqualizer.txt");
            const string include="# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt";
            File.WriteAllText(config,include);
            var initial=Mix.Decode("1,1,0,0,0,6,2,-2,-2,0,0,1,2,2");
            initial.SetSystemDrive(true);
            string original=LinkedProfile.Format(initial);
            File.WriteAllText(profile,original);
            var link=LinkedProfile.Open(folder,null,_=>true);
            var prefs=new Settings(Path.Combine(dir.FullName,"player.txt")){VolumeWarnings=false,Locale="ru"};
            var studio=new Studio(true,prefs,link);
            try {
                var surface=(Canvas)((Canvas)studio.Preview).Children[0];
                var bass=EqPanels(surface).First().Children.OfType<Fader>().First();
                var power=surface.Children.OfType<Button>().Single(b=>(string)b.ToolTip=="Выключить обработку");
                bass.Set(12);
                var edit=prefs.Current;
                Assert(edit.Enabled && !edit.UsesSystemEffect && edit.Bass==12,"Bass-only edit at zero Master");
                using var changes=new FileSystemWatcher(folder);
                int temporary=0;
                changes.Created+=(_,e)=>{ if(e.Name.EndsWith(".tmp",StringComparison.OrdinalIgnoreCase)) Interlocked.Increment(ref temporary); };
                changes.EnableRaisingEvents=true;
                void Finish(Task task) {
                    var frame=new DispatcherFrame();
                    task.ContinueWith(_=>frame.Continue=false,TaskScheduler.Default);
                    Dispatcher.PushFrame(frame);
                    task.GetAwaiter().GetResult();
                }
                using(var reader=File.OpenRead(profile)) {
                    var pending=studio.WriteProfile(edit);
                    Assert(!pending.IsCompleted,"Bass writer blocked by the reader");
                    power.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    Assert(!prefs.Current.Enabled,"Power off with pending bass");
                    Finish(pending);
                    Assert(File.ReadAllText(profile)==original && link.Current.Bass==0,"No stale GraphicEQ committed");
                }
                Finish(studio.WriteProfile(prefs.Current));
                Assert(File.ReadAllText(profile)==LinkedProfile.Format(prefs.Current) && File.ReadAllText(config)==include,
                    "Bypass preserves settings as comments and leaves config.txt untouched");
                if((File.GetAttributes(Path.GetTempPath())&FileAttributes.ReparsePoint)==0)
                    Assert(Volatile.Read(ref temporary)==0,"No early temporary-file reload in the watched directory");
            } finally { studio.Close(); }
        } finally { dir.Delete(true); }
        Console.WriteLine("Zero-Master bass cancellation, isolated staging and bypass passed");
    }
    static void TestMediaAndRecovery()
    {
        var tab=BrowserTitle.Parse("(3) Artist - Track - YouTube - Google Chrome");
        Assert(tab?.Title=="Artist - Track" && tab.TitleOnly && !tab.CanToggle && tab.Target==null,"YouTube caption fallback");
        Assert(BrowserTitle.Parse("Track - YouTube Music — Mozilla Firefox")?.Source=="YouTube Music" && BrowserTitle.Parse("YouTube - Google Chrome")==null,"Only video titles");
        var spotify=new MediaRemote.Info { Source="Spotify" };
        var browser=new MediaRemote.Info { Source="Chrome", Playing=true };
        Assert(MediaRemote.Choose(new[]{spotify,tab},null)==tab,"YouTube before paused Spotify");
        Assert(MediaRemote.Choose(new[]{spotify,browser},null)==browser,"Live controls before paused Spotify");
        spotify.Playing=true;
        Assert(MediaRemote.Choose(new[]{spotify,tab},null)==spotify && MediaRemote.Choose(new[]{spotify,tab},"YouTube")==tab,"Manual source choice");
        var retry=new OutputMeter.RetryPolicy();
        Assert(retry.CanOpen("A") && retry.Failure()==2500 && retry.CanOpen("A") && retry.Failure()==8000,"Retry backoff");
        retry.Failure(); Assert(!retry.CanOpen("A") && retry.CanOpen("B"),"Broken endpoint suspension");
        retry.Failure(); retry.Stable(); Assert(retry.Failure()==2500,"Retry recovery");
        Console.WriteLine("Browser, source selection and output retry tests passed");
    }
    static void TestSafeFallback()
    {
        string file=Path.Combine(Path.GetTempPath(),Guid.NewGuid()+".txt");
        try {
            var drive=Mix.Decode("1,1,8,48,12,4,2,-1,-2,-1,0,1,2,1");
            drive.DriveVersion=3; drive.LegacyBass=true;
            var prefs=new Settings(file){ Current=drive,Favorite=drive.Copy(),VolumeWarnings=false,Locale="ru" };
            Settings Reopen() { var s=new Settings(file); s.Load(); return s; }
            prefs.Save(prefs.Snapshot());
            var local=Reopen();
            Assert(!local.Current.Enabled && local.Current.Master==0 && !local.Current.SystemDrive && !local.VolumeWarnings,"No system master in local fallback");
            Assert(local.Favorite.SameProfile(drive) && drive.Master==48 && drive.Enabled,"Preserve favorite and active mix");
            local.Current.RestoreFavorite(local.Favorite);
            Assert(local.Current.Master==0 && !local.Current.SystemDrive,"No system preset gain in local mode");
            File.WriteAllText(file,drive.Encode()+"\r\n\r\n3,1,1,1,0,ru");
            var old=Reopen();
            Assert(!old.Current.Enabled && old.Current.Master==0 && old.Current.Bass==8,"Ambiguous pre-2.1.8 snapshot is safe");
            File.WriteAllText(file,drive.Encode()+"\r\n"+drive.Encode()+"\r\n3,1,1,1,0,ru,local,punch\r\nlocal");
            old=Reopen();
            Assert(old.Current.Enabled && old.Current.Master==0 && old.Current.Bass==8 && !old.VolumeWarnings,"No automatic local +48 on restart");
            old.Current.RestoreFavorite(old.Favorite);
            Assert(old.Current.Master==0 && old.Current.Bands[0]==12,"No local preset gain replay");
            prefs.Current=new Mix { Master=5 }; prefs.Save(prefs.Snapshot());
            Assert(Reopen().Current.Master==5,"Explicit local gain round trip");
            prefs.Linked=true; prefs.Save(prefs.Snapshot());
            Assert(Reopen().Current.Master==0 && !Reopen().Current.Enabled,"Linked EQ without module also has safe fallback");
            Console.WriteLine("Settings migration, system/local gain isolation and favorite curve passed");
        } finally { File.Delete(file); }
    }
    static void TestZeroMaster()
    {
        var dir=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            string profile=Path.Combine(dir.FullName,"SacredEqualizer.txt");
            File.WriteAllText(Path.Combine(dir.FullName,"config.txt"),"# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt");
            string Active(Mix mix)=>string.Join("\n",LinkedProfile.Format(mix).Split('\n').Where(line=>!line.StartsWith("#")));
            foreach(int bass in new[]{0,6,24}) foreach(bool auto in new[]{true,false}) foreach(bool shelf in new[]{false,true}) {
                var dry=Mix.Decode("1,1,0,0,12,2,0,-1,-2,-1,0,1,2,1");
                dry.Bass=bass; dry.Auto=auto; dry.LegacyBass=shelf;
                var ready=dry.Copy(); ready.SetSystemDrive(true);
                string zero=LinkedProfile.Format(ready);
                Assert(Active(dry)==Active(ready) && !zero.Contains("VSTPlugin:") && ready.LocalBoost==0,"Zero boost has exactly the same active lines as EQ without a module");
                if(bass==0 && auto) Assert(zero.Contains("Preamp: -13 dB"),"Keep the original headroom on the +12 dB sub-bass curve");
                string v219=zero.Replace("# Controls:","VSTPlugin: Library SacredMaster4.dll Drive 0\r\n# Controls:");
                File.WriteAllText(profile,v219);
                var link=LinkedProfile.Open(dir.FullName,null,_=>false);
                Assert(link.NeedsCorrection && link.Current.DriveVersion==4 && File.ReadAllText(profile)==v219,"Recognize exact 2.1.9 zero profile without writing it");
                try { link.NotifyChange(); throw new Exception("Reloaded old effect during migration"); } catch(IOException) { }
                link.Apply(link.InitialMix());
                Assert(File.ReadAllText(profile)==zero && !LinkedProfile.Open(dir.FullName,null).NeedsCorrection,"Remove only the old zero VST, including when DLL is missing");
                string modified=v219.Replace("Drive 0","Drive 0.5");
                File.WriteAllText(profile,modified);
                try { LinkedProfile.Open(dir.FullName,null); throw new Exception("Mismatched 2.1.9 drive accepted"); } catch(InvalidDataException) { }
                Assert(File.ReadAllText(profile)==modified,"Preserve foreign edits");
            }
            var reset=new Mix(); reset.SetSystemDrive(true);
            var boost=reset.Copy(); boost.Master=48;
            File.WriteAllText(profile,LinkedProfile.Format(reset));
            using var stop=new System.Threading.CancellationTokenSource();
            int checks=0;
            // Simulate resetting the dial while a positive write is waiting for
            // the final verification immediately before File.Replace.
            var pending=LinkedProfile.Open(dir.FullName,null,_=>{ if(++checks==2) stop.Cancel(); return true; });
            try { pending.Apply(boost,stop.Token); throw new Exception("Obsolete boost committed after reset"); } catch(OperationCanceledException) { }
            Assert(!File.ReadAllText(profile).Contains("VSTPlugin:") && pending.Current.Master==0 && dir.GetFiles("*.tmp").Length==0,"Reset cancels a pending boost and cleans up");
            pending.Apply(boost);
            pending.Apply(reset);
            Assert(!File.ReadAllText(profile).Contains("VSTPlugin:") && !pending.Current.UsesSystemEffect,"Reset removes an already committed boost");
            Console.WriteLine("Zero Master: EQ parity, v2.1.9 migration, cancellation and reset passed");
        } finally { dir.Delete(true); }
    }
    static void TestSystemDrive()
    {
        var dir=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            var profile=Path.Combine(dir.FullName,"SacredEqualizer.txt");
            var settings=Path.Combine(dir.FullName,"player.txt");
            var dll=Path.Combine(dir.FullName,MasterModule.Name);
            var config=Path.Combine(dir.FullName,"config.txt");
            const string include="# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt";
            File.WriteAllText(config,include);
            var previous=Mix.Decode("1,1,0,48,12,4,2,-1,-2,-1,0,1,2,1");
            File.WriteAllText(profile,LinkedProfile.Format(previous));
            using(var resource=typeof(MasterModule).Assembly.GetManifestResourceStream(MasterModule.Name))
            using(var file=File.Create(dll)) resource.CopyTo(file);
            Assert(MasterModule.Matches(dll),"Bundled module matches");
            LinkedProfile Open()=>LinkedProfile.Open(dir.FullName,null,version=>version==MasterModule.Version && MasterModule.Matches(dll));
            var link=Open();
            var m=link.Current.Copy();
            Assert(!m.SystemDrive && m.SystemMaster==1 && !File.ReadAllText(profile).Contains("VSTPlugin:"),"Old +48 never arms system drive");
            Assert(link.InitialMix().LocalBoost==0 && link.InitialMix().Master==1,"No hidden +47 on local playback after update");
            foreach(string locale in Lang.Codes) {
                var ui=new Studio(true,new Settings(settings){Locale=locale,VolumeWarnings=false},link);
                var view=(Canvas)ui.Preview;
                var face=EqPanels((Canvas)view.Children[0]).First();
                var connect=face.Children.OfType<Button>().Single(b=>(string)b.Content==Lang.T("Усилить весь звук  ›"));
                Assert(connect.Visibility==Visibility.Visible,"Show system master option for a linked profile");
                connect.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Capture(view,"bin/Tests/master-"+locale+".png");
                ClickPrompt(view,Lang.T("Отмена"));
                ui.Close();
            }
            Assert(File.ReadAllText(profile)==LinkedProfile.Format(previous),"Preview and cancellation do not touch APO");
            m.SetSystemDrive(true);
            link.Apply(m);
            Assert(m.Master==0 && !File.ReadAllText(profile).Contains("VSTPlugin:") && Open().Current.SystemDrive,"Choose module without loading it at zero");
            var baseline=m.SystemPreamp;
            foreach(int level in Enumerable.Range(1,Mix.MaxMaster)) {
                m=m.Copy(); m.Master=level;
                string text=LinkedProfile.Format(m);
                var vst=text.Split('\n').Single(x=>x.StartsWith("VSTPlugin: Library SacredMaster4.dll Drive "));
                double drive=double.Parse(vst.Split(' ').Last(),CultureInfo.InvariantCulture);
                Assert(text.IndexOf("GraphicEQ:")<text.IndexOf("VSTPlugin:") && Math.Abs(drive*48-level)<.00001,"System gain routing");
                Assert(m.SystemLevel==baseline+level && m.SystemPreamp==baseline && m.LocalBoost==0,"No unprotected or double gain");
            }
            link.Apply(m);
            link=Open();
            Assert(link.Current.SystemDrive && link.Current.Master==0 && link.NeedsCorrection,"Do not resume high gain on restart");
            link.Apply(link.InitialMix());
            Assert(!Open().NeedsCorrection && !File.ReadAllText(profile).Contains("VSTPlugin:"),"Correction removes the module from the audio path");
            File.SetLastWriteTimeUtc(profile,DateTime.UtcNow.AddDays(-1));
            var beforeReset=File.GetLastWriteTimeUtc(profile);
            link.NotifyChange();
            Assert(File.GetLastWriteTimeUtc(profile)>beforeReset && File.ReadAllText(profile)==LinkedProfile.Format(link.Current),"Renotify an unchanged reset profile");
            int checks=0;
            link=LinkedProfile.Open(dir.FullName,null,version=>{ checks++; return version==4 && MasterModule.Matches(dll); });
            var prefsUI=new Settings(settings){Locale="ru",VolumeWarnings=false};
            var studio=new Studio(true,prefsUI,link);
            var master=EqPanels((Canvas)((Canvas)studio.Preview).Children[0]).First().Children.OfType<Fader>().Last();
            int initialChecks=checks;
            for(int step=0;step<4;step++) master.Scroll(120);
            master.BeginDrag(); master.MoveDrag(new Point(165,0),false);
            Assert(prefsUI.Current.Master==4,"Pending wheel input is preserved during a drag");
            master.EndDrag(true);
            Assert(prefsUI.Current.Master==48 && link.Current.Master==0,"One linked drag can pass the pending profile value");
            master.Set(0);
            for(int step=1;step<=48;step++) {
                master.Scroll(120);
                Assert(prefsUI.Current.Master==step,"No lost wheel steps while the profile write is pending");
            }
            Assert(initialChecks>0 && checks==initialChecks,"No synchronous DLL reads on repeated adjustments");
            link.Apply(prefsUI.Current);
            Assert(checks>initialChecks && File.ReadAllText(profile).Contains("SacredMaster4.dll Drive 1\r\n"),"Recheck DLL upon actual profile write");
            studio.Close();
            var low=m.Copy(); low.Master=5; link.Apply(low);
            Assert(Open().Current.Master==5 && !Open().NeedsCorrection,"Low v4 boost round trip");
            foreach(int oldVersion in new[]{1,2,3}) foreach(int oldLevel in new[]{0,1,48}) {
                var oldDrive=m.Copy(); oldDrive.DriveVersion=oldVersion; oldDrive.Master=oldLevel;
                string legacyText=LinkedProfile.Format(oldDrive);
                File.WriteAllText(profile,legacyText);
                link=LinkedProfile.Open(dir.FullName,null,version=>version<4 || MasterModule.Matches(dll));
                Assert(link.Current.DriveVersion==oldVersion && link.Current.Master==0 && link.NeedsCorrection==(oldLevel>0) && File.ReadAllText(profile)==legacyText,"Read legacy drive without rearming it");
                var upgraded=link.InitialMix();
                link.Apply(upgraded);
                Assert(!File.ReadAllText(profile).Contains("VSTPlugin:") && !Open().NeedsCorrection,"Legacy gain removed on correction");
                if(oldLevel>0) {
                    try { link.Apply(oldDrive); throw new Exception("Legacy plug-in rearmed"); } catch(IOException) { }
                    var ui=new Studio(true,new Settings(settings){Locale="ru",VolumeWarnings=false},link);
                    var view=(Canvas)ui.Preview;
                    var dial=EqPanels((Canvas)view.Children[0]).First().Children.OfType<Fader>().Last();
                    dial.Set(1); ClickPrompt(view,"Отмена"); ui.Close();
                    Assert(!File.ReadAllText(profile).Contains("VSTPlugin:"),"Old plug-in never enabled by a gesture");
                }
                upgraded.SetSystemDrive(true);
                link.Apply(upgraded);
                Assert(Open().Current.DriveVersion==4 && Open().Current.Master==0 && !File.ReadAllText(profile).Contains("VSTPlugin:"),"Explicit upgrade starts at zero without VST");
                upgraded.RestoreFavorite(oldDrive);
                Assert(upgraded.Master==0 && !upgraded.LegacyDrive,"Do not transfer legacy preset gain");
            }
            link.Apply(m);
            var pending=m.Copy(); pending.Bass=8;
            link.BypassAsync(pending).GetAwaiter().GetResult();
            var afterExit=Open().Current;
            Assert(!afterExit.Enabled && afterExit.Master==48 && afterExit.Bass==8 && afterExit.SystemDrive && pending.Enabled,"Exit bypass retains levels and latest edits");
            Assert(File.ReadAllLines(profile).All(x=>x.StartsWith("#")) && File.ReadAllText(config)==include,"Exit removes all active filters from the managed profile only");
            var prefs=new Settings(settings) { Favorite=m.Copy() };
            prefs.Save(prefs.Snapshot()); prefs=new Settings(settings); prefs.Load();
            var recalled=m.Copy(); recalled.RestoreFavorite(previous);
            Assert(recalled.SystemDrive && recalled.Master==0,"Legacy preset never raises system gain");
            recalled.RestoreFavorite(prefs.Favorite);
            Assert(recalled.Master==0 && prefs.Favorite.DriveVersion==4 && prefs.Favorite.Master==48,"Remember system preset type without restoring high gain");
            Assert(Open().InitialMix().Master==0,"Do not rearm saved boost on power on");
            var off=m.Copy(); off.Enabled=false;
            link.Apply(off);
            Assert(File.ReadAllLines(profile).All(x=>x.StartsWith("#")) && Open().Current.SystemDrive,"Bypass also unloads effect");
            link=Open();
            File.WriteAllText(dll,"other");
            try { link.Apply(m); throw new Exception("Mismatched module accepted"); } catch(IOException) { }
            var guarded=m.Copy(); guarded.Master=0;
            Assert(File.ReadAllText(profile)==LinkedProfile.Format(off),"Keep bypass if module is missing or changed");
            var missing=new Studio(true,new Settings(settings){Locale="ru"},link);
            var missingView=(Canvas)missing.Preview;
            var button=EqPanels((Canvas)missingView.Children[0]).First().Children.OfType<Button>().Single(b=>(string)b.Content=="Модуль недоступен  ›");
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            ClickPrompt(missingView,"Отмена");
            missing.Close();
            Assert(File.ReadAllText(profile)==LinkedProfile.Format(off),"Cancelling module recovery preserves profile");
            File.WriteAllText(profile,LinkedProfile.Format(m));
            link=Open();
            Assert(link.NeedsCorrection && !link.Current.SystemDrive && link.Current.Master==0,"Missing module must be detached before restoring its file");
            link.Apply(link.InitialMix());
            Assert(!File.ReadAllText(profile).Contains("VSTPlugin:"),"Can safely disconnect a mismatched module");
            link.Apply(guarded);
            link.NotifyChange();
            Assert(!File.ReadAllText(profile).Contains("VSTPlugin:") && !Open().NeedsCorrection,"Reset never needs the DLL");
            var disconnected=link.InitialMix(); disconnected.SetSystemDrive(false);
            link.Apply(disconnected);
            Assert(!File.ReadAllText(profile).Contains("VSTPlugin:"),"Can remove unavailable guard at unity");
            m.SetSystemDrive(false); link.Apply(m);
            Assert(!Open().Current.SystemDrive && !File.ReadAllText(profile).Contains("VSTPlugin:") && File.ReadAllText(config)==include,"Disconnect without changing config.txt");
            Console.WriteLine("System master: 48 steps, zero start, preset migration, no double gain, bypass and missing module passed");
        } finally { dir.Delete(true); }
    }
    static void TestSystemBypass()
    {
        var folder=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            var profile=Path.Combine(folder.FullName,"SacredEqualizer.txt");
            var config=Path.Combine(folder.FullName,"config.txt");
            const string include="# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt";
            File.WriteAllText(config,include);
            var boost=Mix.Decode("1,1,24,48,12,4,2,-1,-2,-1,0,1,2,1");
            var off=boost.Copy(); off.Enabled=false;
            File.WriteAllText(profile,LinkedProfile.Format(boost));
            LinkedProfile Open()=>LinkedProfile.Open(folder.FullName,null);
            var link=Open();
            link.Apply(off);
            var text=File.ReadAllText(profile);
            Assert(File.ReadAllLines(profile).All(line=>line.StartsWith("#")),"No active filters in bypass");
            link=Open();
            Assert(link.Current.Encode()==off.Encode() && !link.NeedsCorrection,"Preserve disabled levels on update");
            File.SetLastWriteTimeUtc(profile,DateTime.UtcNow.AddDays(-1));
            var before=File.GetLastWriteTimeUtc(profile);
            link.NotifyBypass();
            Assert(File.GetLastWriteTimeUtc(profile)>before && File.ReadAllText(profile)==text && File.ReadAllText(config)==include,"Notify on restart without editing either file");
            link.Apply(boost);
            Assert(File.ReadAllText(profile).Contains("GraphicEQ:"),"Re-enable saved profile");
            link.Apply(off);
            File.WriteAllText(profile,"# external");
            try { link.BypassAsync(boost).GetAwaiter().GetResult(); throw new Exception("Exit overwrote another editor"); } catch(IOException) { }
            try { link.NotifyBypass(); throw new Exception("Notified an unrelated profile"); } catch(IOException) { }
            try { link.Apply(off); throw new Exception("Ignored external edit to a cached bypass"); } catch(IOException) { }
            Assert(File.ReadAllText(profile)=="# external","Never replace other profiles");
            Console.WriteLine("System bypass, reload notification and external changes passed");
        } finally { folder.Delete(true); }
    }
    static void TestMigration()
    {
        var folder=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")));
        try {
            var legacy=Path.Combine(folder.FullName,"settings.txt");
            var profile=Path.Combine(folder.FullName,"SacredEqualizer.txt");
            var mix=new Mix(); mix.Tone(1); mix.Bass=5; mix.Bands[0]=12; mix.LegacyBass=true;
            var original=LinkedProfile.Format(mix,false);
            File.WriteAllText(profile,original);
            File.WriteAllText(Path.Combine(folder.FullName,"config.txt"),"# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt");
            mix.Bass=9; File.WriteAllText(legacy,mix.Encode());
            var link=LinkedProfile.Open(folder.FullName,legacy);
            Assert(link.Current.Bass==5 && link.Current.Preamp==-18 && File.ReadAllText(profile)==original,"Preserve live levels");
            var legacyCurve=link.Current.Copy();
            link.BypassAsync(legacyCurve).GetAwaiter().GetResult();
            link=LinkedProfile.Open(folder.FullName,legacy);
            Assert(!link.Current.Enabled && link.Current.LegacyBass && link.Current.GainAtBand(0)==legacyCurve.GainAtBand(0),"Preserve shelf after bypass and restart");
            link.Apply(mix);
            Assert(LinkedProfile.Open(folder.FullName,legacy).Current.Bass==9,"System profile round trip");
            var old=Mix.Decode("1,1,0,24,12,4,2,-1,-2,-1,0,1,2,1");
            var unsafeText=LinkedProfile.Format(old).Replace("Preamp: -12 dB","Preamp: 11 dB");
            File.WriteAllText(profile,unsafeText);
            link=LinkedProfile.Open(folder.FullName,legacy);
            Assert(link.NeedsCorrection && link.Current.Master==0 && File.ReadAllText(profile)==unsafeText,"Old boost requires consent");
            link.Apply(link.Current);
            Assert(!link.NeedsCorrection && File.ReadAllText(profile).Contains("Preamp: -13 dB"),"Old gain corrected");
            var punch=link.Current.Copy(); punch.Bass=6;
            Assert(punch.SystemPreamp==-13 && punch.GainAtBand(0)==12 && punch.GainAtBand(1)==10 && punch.Gain(5)==7.75,"Boost audible bass without further attenuating the mix");
            link.Apply(punch);
            var updated=LinkedProfile.Open(folder.FullName,legacy);
            Assert(!updated.Current.LegacyBass && !updated.NeedsCorrection && updated.Current.Bass==6,"Adaptive bass profile round trip");
            old.Master=48;
            link.Apply(old);
            link=LinkedProfile.Open(folder.FullName,legacy);
            Assert(!link.NeedsCorrection && link.Current.Master==48 && link.Current.LocalBoost==47 && File.ReadAllText(profile).Contains("Preamp: -12 dB"),"APO capped with local boost");
            foreach(bool auto in new[]{true,false}) for(int master=0;master<=48;master++) {
                old.Auto=auto; old.Master=master;
                Assert(old.SystemPreamp+old.Peak<=0 && old.LocalBoost+old.SystemMaster==master,"No uncapped boost into APO");
            }
            File.WriteAllText(profile,"# external");
            try { link.Apply(new Mix()); throw new Exception("External edit lost"); } catch(IOException) { }
            Assert(File.ReadAllText(profile)=="# external","Conflict protection");
        } finally { folder.Delete(true); }
    }
    static void TestSaveButton()
    {
        string file=Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N")+".txt");
        var window=new Studio(true,new Settings(file){ Locale="ru" });
        try {
            window.ShowDrawer(true,true);
            var drawer=Panel((Canvas)window.Preview,"Пресеты");
            Button Find(string title)=>drawer.Children.OfType<Button>().Single(b=>b.Content.ToString()==title);
            void Click(Button b)=>b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var button=Find("Сохранить");
            Click(button);
            var loaded=new Settings(file); loaded.Load();
            Assert(loaded.Favorite.Matches(1) && (string)button.Content=="Сохранено","Save and reload");
            Click(Find("Сильный бас")); Click(button);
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

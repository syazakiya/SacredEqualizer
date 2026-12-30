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
            Icon();
            var window=new Studio(true);
            var view=(Canvas)window.Preview;
            var surface=view.Children.OfType<Canvas>().First();
            var dials=((Canvas)surface.Children.OfType<Border>().First(b=>b.Child is Canvas).Child).Children.OfType<Fader>().ToArray();
            Assert(dials[0].Drag(0,50,false)==10 && dials[1].Drag(0,-37.5,false)==-10,"Normal drag");
            Assert(dials[0].Drag(0,36,true)==3 && dials[1].Drag(0,1000,false)==24,"Precision and clamping");
            Capture(view,"preview.png");
            window.ShowDrawer(true);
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
            using(var dc=art.RenderOpen()) { dc.PushTransform(new ScaleTransform(size/64.0,size/64.0)); Art.Logo(dc); dc.Pop(); }
            var data=Png(art,size,size);
            file.Write((byte)size); file.Write((byte)size); file.Write((short)0);
            file.Write((short)1); file.Write((short)32); file.Write(data.Length); file.Write(offset);
            long pos=file.BaseStream.Position; file.BaseStream.Position=offset; file.Write(data);
            file.BaseStream.Position=pos; offset+=data.Length;
        }
    }
}

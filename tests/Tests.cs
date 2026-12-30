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
            ApoTests.Run();
            var mix=new Mix();
            Assert(!mix.Profile().Contains("GraphicEQ") && mix.Profile().Contains("Preamp: 0 dB"),"Flat");
            for(int i=0;i<Mix.Names.Length;i++)
            {
                mix.Tone(i);
                Assert(mix.Matches(i),"Preset");
                for(int b=0;b<=24;b++)
                {
                    mix.Bass=b;
                    Assert(!mix.Risk && mix.Gain(0)==b+mix.Bands[0] && mix.Gain(15)==mix.Bands[9],"Compensation");
                    var profile=mix.Profile();
                    Assert(!profile.Contains(",") && profile.Contains("Stage: post-mix"),"Formatting");
                    Assert(profile==Mix.Decode(mix.Encode()).Profile(),"Round trip");
                }
            }
            mix.Tone(0);mix.Master=24;
            Assert(mix.Risk && mix.Profile().Contains("Preamp: 24 dB"),"Amplifier");
            mix.Enabled=false;
            Assert(!mix.Profile().Contains("Preamp") && !mix.Risk,"Bypass");
            mix.Enabled=true;mix.Master=0;mix.Bass=24;mix.Auto=false;
            Assert(mix.Risk && mix.Profile().Contains("31 24;"),"Bass boost");
            Console.WriteLine("APO and EQ tests passed");
            var app = new Application();
            Icon();
            var window=new Studio(true);
            var view=(Canvas)window.Preview;
            Capture(view,"preview.png");
            var setup=view.Children.OfType<Button>().Single(b=>b.Content.ToString()=="Подключить");
            setup.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Capture(view,"bin/Tests/setup.png");
            window.Close();
            Console.WriteLine("WPF smoke test passed");
            return 0;
        }
        catch(Exception ex) { Console.Error.WriteLine(ex); return 1; }
    }
    static void Capture(FrameworkElement view,string path)
    {
        view.Measure(new Size(1000,792)); view.Arrange(new Rect(0,0,1000,792)); view.UpdateLayout();
        File.WriteAllBytes(path,Png(view,1000,792));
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

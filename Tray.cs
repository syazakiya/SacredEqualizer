using System;
using System.Drawing;
using System.Reflection;
using System.Threading;
using Forms=System.Windows.Forms;

namespace SacredEqualizer;

// Keep the menu responsive even if a device driver blocks the WPF dispatcher.
internal sealed class Tray : IDisposable
{
    readonly Action restore, exit;
    readonly Thread thread;
    volatile Forms.Control bridge;
    volatile bool stopping;
    public bool Ready=>bridge!=null && !stopping;

    public Tray(Action restore,Action exit)
    {
        this.restore=restore; this.exit=exit;
        thread=new Thread(Run) { IsBackground=true,Name="Sacred Equalizer tray" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }
    void Run()
    {
        try {
            using var control=new Forms.Control();
            _=control.Handle;
            using var icon=Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
            using var menu=new Forms.ContextMenuStrip { ShowImageMargin=false,BackColor=Color.FromArgb(29,31,38),ForeColor=Color.White };
            using var notify=new Forms.NotifyIcon { Icon=icon,Text="Sacred Equalizer",ContextMenuStrip=menu };
            using var timeout=new Forms.Timer { Interval=5000 };
            timeout.Tick+=(_,_)=>{
                // The user explicitly requested full exit; only stop this app, never a service or another process.
                timeout.Stop(); notify.Visible=false; Environment.Exit(0);
            };
            var open=menu.Items.Add(Lang.T("Открыть"),null,(_,_)=>restore());
            menu.Items.Add(new Forms.ToolStripSeparator());
            var quit=menu.Items.Add(Lang.T("Полностью выйти"),null,(_,_)=>{ timeout.Start(); exit(); });
            menu.Opening+=(_,_)=>{ open.Text=Lang.T("Открыть"); quit.Text=Lang.T("Полностью выйти"); };
            notify.MouseClick+=(_,args)=>{ if(args.Button==Forms.MouseButtons.Left) restore(); };
            notify.Visible=true;
            bridge=control;
            if(!stopping) Forms.Application.Run();
            notify.Visible=false;
        } catch(Exception ex) { System.Diagnostics.Trace.WriteLine(ex.Message); }
        finally { bridge=null; if(!stopping) restore(); }
    }
    public void Dispose()
    {
        stopping=true;
        try { bridge?.BeginInvoke((Action)Forms.Application.ExitThread); }
        catch(InvalidOperationException) { }
        thread.Join(500);
    }
}

using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

namespace SacredEqualizer;

// Only the selected tab's public window caption is available without a media session.
internal static class BrowserTitle
{
    delegate bool WindowCallback(IntPtr window,IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowCallback callback,IntPtr param);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window,StringBuilder value,int length);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window,StringBuilder value,int length);

    static readonly Regex Caption=new(@"^(?:\(\d+\) )?(.+) - (YouTube(?: Music)?)(?: (?:-|—) (?:Google Chrome|Mozilla Firefox|Brave|Opera|Vivaldi|(?:.{1,100} - )?Microsoft[\u200B ]*Edge))?$",RegexOptions.CultureInvariant);
    internal static MediaRemote.Info Parse(string text)
    {
        var match=Caption.Match(text);
        if(!match.Success) return null;
        string title=match.Groups[1].Value.Trim();
        if(title.Length==0) return null;
        return new MediaRemote.Info { Title=title, Source=match.Groups[2].Value, TitleOnly=true };
    }

    public static MediaRemote.Info Find()
    {
        MediaRemote.Info result=null;
        var buffer=new StringBuilder(1024);
        EnumWindows((handle,_)=>{
            if(!IsWindowVisible(handle) || GetClassName(handle,buffer,buffer.Capacity)==0) return true;
            if(buffer.ToString() is not ("Chrome_WidgetWin_1" or "MozillaWindowClass")) return true;
            if(GetWindowText(handle,buffer,buffer.Capacity)>0) result=Parse(buffer.ToString());
            return result==null;
        },IntPtr.Zero);
        return result;
    }
}

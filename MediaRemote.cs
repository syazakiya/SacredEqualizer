using System;
using System.IO;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Media.Imaging;
using Windows.Media.Control;
using Session=Windows.Media.Control.GlobalSystemMediaTransportControlsSession;
using Manager=Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager;
using Status=Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus;

namespace SacredEqualizer;

// Windows publishes metadata and transport controls, not a writable audio stream.
internal sealed class MediaRemote
{
    Manager manager;
    string artworkKey;
    BitmapImage artwork;
    public sealed class Info
    {
        public string Source,Title,Artist;
        public bool TitleOnly;
        internal Session Target;
        internal GlobalSystemMediaTransportControlsSessionMediaProperties Metadata;
        internal string[] Choices=Array.Empty<string>();
        public BitmapImage Cover;
        public bool Playing,CanToggle,CanNext,CanPrevious,CanSeek;
        public double Seconds,Length,Rate;
        public DateTimeOffset Updated;
        public double Position=>Math.Min(Length,Math.Max(0,Seconds+(Playing?Rate*Math.Max(0,(DateTimeOffset.UtcNow-Updated).TotalSeconds):0)));
    }
    internal static int Priority(string id,bool playing)
    {
        id=id.ToLowerInvariant();
        int score=id.Contains("spotify")?3:id.Contains("yandex") || id.Contains("ymusic") || id.Contains("яндекс")?2:0;
        return score+(playing?10:0);
    }
    static string Name(string id)
    {
        string lower=id.ToLowerInvariant();
        if(lower.Contains("youtube")) return "YouTube";
        if(lower.Contains("chrome")) return "Chrome";
        if(lower.Contains("firefox")) return "Firefox";
        if(lower.Contains("brave")) return "Brave";
        if(lower.Contains("webview")) return "WebView";
        if(lower.Contains("msedge") || lower.Contains("microsoftedge")) return "Edge";
        switch(Priority(id,false)) {
            case 3:return "Spotify";
            case 2:return "Яндекс Музыка";
            default:return id.EndsWith(".exe",StringComparison.OrdinalIgnoreCase)?id.Substring(0,id.Length-4):id;
        }
    }
    internal static Info Choose(IEnumerable<Info> candidates,string preferred)
    {
        var ranked=candidates.OrderByDescending(x=>x.TitleOnly?5:Priority(x.Source,x.Playing)).ToArray();
        if(ranked.Length==0) return null;
        var result=ranked.FirstOrDefault(x=>x.Source==preferred)??ranked[0];
        result.Choices=ranked.Select(x=>x.Source).Distinct().OrderBy(x=>x,StringComparer.Ordinal).ToArray();
        return result;
    }
    public async Task<Info> Read(string preferred)
    {
        var choices=new List<Info>();
        var tab=BrowserTitle.Find();
        try {
            manager??=await Manager.RequestAsync();
            var active=manager.GetCurrentSession();
            foreach(var candidate in manager.GetSessions().OrderByDescending(s=>s==active)) {
                try {
                    var playback=candidate.GetPlaybackInfo();
                    if(playback?.PlaybackStatus is not (Status.Playing or Status.Paused)) continue;
                    var metadata=await candidate.TryGetMediaPropertiesAsync();
                    if(metadata==null) continue;
                    var info=Describe(candidate,metadata,playback);
                    if(tab!=null && (info.Source is "Chrome" or "Firefox" or "Edge" or "Brave" or "YouTube" || info.Source.StartsWith("Opera",StringComparison.OrdinalIgnoreCase)) &&
                        string.Equals(info.Title?.Trim(),tab.Title,StringComparison.OrdinalIgnoreCase)) {
                        info.Source=tab.Source; tab=null;
                    }
                    choices.Add(info);
                } catch(Exception) { /* One expired session must not hide the others. */ }
            }
        } catch(Exception) { manager=null; }
        if(tab!=null) choices.Add(tab);
        var result=Choose(choices,preferred);
        if(result?.Target!=null) await LoadCover(result);
        return result;
    }
    static Info Describe(Session selected,GlobalSystemMediaTransportControlsSessionMediaProperties metadata,GlobalSystemMediaTransportControlsSessionPlaybackInfo playback)
    {
            var controls=playback.Controls;
            var timeline=selected.GetTimelineProperties();
            var result=new Info {
                Target=selected, Metadata=metadata,
                Title=metadata.Title, Artist=metadata.Artist, Source=Name(selected.SourceAppUserModelId),
                Playing=playback.PlaybackStatus==Status.Playing, CanNext=controls.IsNextEnabled,
                CanPrevious=controls.IsPreviousEnabled,CanToggle=controls.IsPlayPauseToggleEnabled ||
                    (playback.PlaybackStatus==Status.Playing?controls.IsPauseEnabled:controls.IsPlayEnabled),
                Seconds=timeline.Position.TotalSeconds,Length=Math.Max(0,timeline.EndTime.TotalSeconds),
                Updated=timeline.LastUpdatedTime,Rate=playback.PlaybackRate??1,
                CanSeek=controls.IsPlaybackPositionEnabled && timeline.EndTime>TimeSpan.Zero
            };
            if(result.Updated.Year<2000 || result.Rate<=0) result.Updated=DateTimeOffset.UtcNow;
            return result;
    }
    async Task LoadCover(Info result)
    {
        try {
            var metadata=result.Metadata;
            var key=result.Source+"\n"+result.Title+"\n"+result.Artist+"\n"+metadata.AlbumTitle;
            if(key!=artworkKey) { artwork=null; artworkKey=key; }
            if(artwork==null && metadata.Thumbnail!=null) {
                try {
                    using var stream=await metadata.Thumbnail.OpenReadAsync();
                    if(stream.Size>0 && stream.Size<=8*1024*1024) {
                        using var file=stream.AsStreamForRead();
                        var bmp=new BitmapImage(); bmp.BeginInit(); bmp.CacheOption=BitmapCacheOption.OnLoad;
                        bmp.DecodePixelWidth=128; bmp.StreamSource=file; bmp.EndInit(); bmp.Freeze(); artwork=bmp;
                    }
                } catch(Exception) { /* Artwork is optional, e.g. during a track change. */ }
            }
            result.Cover=artwork;
        } catch(Exception) { /* A closed browser tab can invalidate the thumbnail. */ }
    }
    public static async Task<bool> Command(Info info,int delta=0,double? seek=null)
    {
        var current=info?.Target;
        if(current==null) return false;
        try {
            if(seek.HasValue) return await current.TryChangePlaybackPositionAsync(TimeSpan.FromSeconds(seek.Value).Ticks);
            if(delta>0) return await current.TrySkipNextAsync();
            if(delta<0) return await current.TrySkipPreviousAsync();
            var state=current.GetPlaybackInfo();
            if(state.Controls.IsPlayPauseToggleEnabled) return await current.TryTogglePlayPauseAsync();
            return state.PlaybackStatus==Status.Playing?await current.TryPauseAsync():await current.TryPlayAsync();
        } catch(Exception) { return false; }
    }
}

using System;
using System.IO;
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
    Session session;
    string artworkKey;
    BitmapImage artwork;
    public sealed class Info
    {
        public string Source,Title,Artist;
        public BitmapImage Cover;
        public bool Playing,CanToggle,CanNext,CanPrevious,CanSeek;
        public double Seconds,Length,Rate;
        public DateTimeOffset Updated;
        public double Position=>Math.Min(Length,Math.Max(0,Seconds+(Playing?Rate*Math.Max(0,(DateTimeOffset.UtcNow-Updated).TotalSeconds):0)));
    }
    internal static int Priority(string id,bool playing)
    {
        id=id.ToLowerInvariant();
        int score=id.Contains("spotify")?3:id.Contains("yandex") || id.Contains("ymusic")?2:0;
        return score+(playing?10:0);
    }
    static string Name(string id)
    {
        switch(Priority(id,false)) {
            case 3:return "Spotify";
            case 2:return "Яндекс Музыка";
            default:return Path.GetFileNameWithoutExtension(id);
        }
    }
    public async Task<Info> Read()
    {
        try {
            manager??=await Manager.RequestAsync();
            Session selected=null;
            int best=0;
            foreach(var candidate in manager.GetSessions()) {
                var state=candidate.GetPlaybackInfo()?.PlaybackStatus;
                if(state!=Status.Playing && state!=Status.Paused) continue;
                int score=Priority(candidate.SourceAppUserModelId,state==Status.Playing);
                if(score>best) { selected=candidate; best=score; }
            }
            if(selected==null) { session=null; return null; }
            var metadata=await selected.TryGetMediaPropertiesAsync();
            var playback=selected.GetPlaybackInfo();
            var controls=playback.Controls;
            var timeline=selected.GetTimelineProperties();
            var result=new Info {
                Title=metadata.Title, Artist=metadata.Artist, Source=Name(selected.SourceAppUserModelId),
                Playing=playback.PlaybackStatus==Status.Playing, CanNext=controls.IsNextEnabled,
                CanPrevious=controls.IsPreviousEnabled,CanToggle=controls.IsPlayPauseToggleEnabled ||
                    (playback.PlaybackStatus==Status.Playing?controls.IsPauseEnabled:controls.IsPlayEnabled),
                Seconds=timeline.Position.TotalSeconds,Length=Math.Max(0,timeline.EndTime.TotalSeconds),
                Updated=timeline.LastUpdatedTime,Rate=playback.PlaybackRate??1,
                CanSeek=controls.IsPlaybackPositionEnabled && timeline.EndTime>TimeSpan.Zero
            };
            if(result.Updated.Year<2000 || result.Rate<=0) result.Updated=DateTimeOffset.UtcNow;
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
            session=selected;
            return result;
        } catch(Exception) { manager=null; session=null; return null; }
    }
    public async Task<bool> Command(int delta=0,double? seek=null)
    {
        var current=session;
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

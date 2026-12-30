using System;
using System.Threading;
using NAudio.CoreAudioApi;
using NAudio.Wave;

namespace SacredEqualizer;

// Loopback measures the entire default multimedia output, including other apps.
internal sealed class OutputMeter : IDisposable
{
    const int StaleMs = 250;
    readonly object gate = new object();
    volatile bool disposed;
    volatile Frame latest;

    sealed class Frame
    {
        public readonly int Tick = Environment.TickCount;
        public readonly float[] Bars;
        public Frame(float[] bars) => Bars = bars;
    }

    public OutputMeter()
    {
        new Thread(Run) { IsBackground = true, Name = "Playback spectrum" }.Start();
    }

    public float[] Levels
    {
        get
        {
            var frame = latest;
            return !disposed && frame != null && unchecked((uint)(Environment.TickCount - frame.Tick)) < StaleMs
                ? frame.Bars : null;
        }
    }

    public void Dispose()
    {
        // Only the worker touches the device: NAudio disposal may join its capture thread.
        lock (gate)
        {
            disposed = true;
            Monitor.Pulse(gate);
        }
    }

    bool WaitForCheck()
    {
        lock (gate)
        {
            if (!disposed) Monitor.Wait(gate, 1000);
            return !disposed;
        }
    }

    void Run()
    {
        while (!disposed)
        {
            try { Capture(); }
            catch (Exception) // Audio service or device temporarily unavailable.
            {
                latest = null;
                WaitForCheck();
            }
            latest = null;
        }
    }

    void Capture()
    {
        using var devices = new MMDeviceEnumerator();
        using var device = devices.GetDefaultAudioEndpoint(DataFlow.Render, Role.Multimedia);
        string id = device.ID;
        using var capture = new WasapiLoopbackCapture(device);
        var format = capture.WaveFormat;
        if (format is WaveFormatExtensible ext) format = ext.ToStandardWaveFormat();
        int width = format.BitsPerSample / 8;
        bool floating = format.Encoding == WaveFormatEncoding.IeeeFloat && format.BitsPerSample == 32;
        bool pcm = format.Encoding == WaveFormatEncoding.Pcm && format.BitsPerSample is 16 or 24 or 32;
        if ((!floating && !pcm) || format.Channels < 1 || format.BlockAlign != width * format.Channels ||
            format.SampleRate is < 8000 or > 768000)
            throw new NotSupportedException("Unsupported playback format.");

        var fft = new SpectrumSource.Analyzer(format.SampleRate);
        int previous = Environment.TickCount;
        capture.DataAvailable += (_, e) =>
        {
            if (disposed || e.BytesRecorded == 0) return;
            int now = Environment.TickCount;
            if (unchecked((uint)(now - previous)) >= StaleMs) fft.Reset();
            previous = now;

            var bytes = e.Buffer;
            bool signal = false;
            int stride = format.BlockAlign;
            for (int i = 0; i + stride <= e.BytesRecorded; i += stride)
            {
                double sum = 0;
                for (int c = 0; c < format.Channels; c++)
                {
                    int p = i + c * width;
                    if (floating) sum += BitConverter.ToSingle(bytes, p);
                    else if (width == 2) sum += BitConverter.ToInt16(bytes, p) / 32768.0;
                    else if (width == 4) sum += BitConverter.ToInt32(bytes, p) / 2147483648.0;
                    else sum += (bytes[p] << 8 | bytes[p+1] << 16 | bytes[p+2] << 24) / 2147483648.0;
                }
                signal |= sum != 0;
                fft.Add(sum / format.Channels);
            }
            if (!signal)
            {
                latest = null;
                fft.Reset();
                return;
            }
            var bars = fft.Levels();
            latest = Array.Exists(bars, value => value > 0) ? new Frame(bars) : null;
        };
        capture.RecordingStopped += (_, _) => latest = null;
        if (disposed) return;
        capture.StartRecording();
        while (WaitForCheck() && capture.CaptureState != CaptureState.Stopped)
        {
            using var current = devices.GetDefaultAudioEndpoint(DataFlow.Render, Role.Multimedia);
            if (current.ID != id) break;
        }
    }
}

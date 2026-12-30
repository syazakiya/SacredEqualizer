using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace SacredEqualizer;

internal sealed class SpectrumSource : IDisposable
{
    public const int Count = 40;
    static readonly float[] Silence = new float[Count];
    readonly object gate = new object();
    readonly Thread worker;
    volatile bool disposed;
    volatile float[] snapshot; // Immutable once published; null means no capture device.

    public SpectrumSource()
    {
        worker = new Thread(Run) { IsBackground = true, Name = "Playback spectrum" };
        worker.SetApartmentState(ApartmentState.STA);
        worker.Start();
    }

    public bool Read(float[] levels)
    {
        if (levels == null) throw new ArgumentNullException(nameof(levels));
        if (levels.Length < Count) throw new ArgumentException("Expected at least 40 bars.", nameof(levels));
        var current = disposed ? null : snapshot;
        Array.Copy(current ?? Silence, levels, Count);
        return current != null;
    }

    public void Dispose()
    {
        lock (gate)
        {
            if (disposed) return;
            disposed = true;
            Monitor.Pulse(gate);
        }
        worker.Join(250); // A stalled driver must not hold up window shutdown.
    }

    bool Stopped(int delay)
    {
        lock (gate)
        {
            if (!disposed) Monitor.Wait(gate, delay);
            return disposed;
        }
    }

    void Run()
    {
        while (!disposed)
        {
            try { Capture(); }
            catch (Exception) // Endpoint unplugged, exclusive playback, audio service restart, etc.
            {
                snapshot = null;
                if (Stopped(1000)) return;
            }
        }
    }

    static string DefaultId(IMMDeviceEnumerator devices)
    {
        devices.GetDefaultAudioEndpoint(0, 1, out var device); // eRender, eMultimedia
        try { device.GetId(out string id); return id; }
        finally { Marshal.ReleaseComObject(device); }
    }

    void Capture()
    {
        var devices = (IMMDeviceEnumerator)new DeviceEnumerator();
        IMMDevice device = null;
        IAudioClient client = null;
        IAudioCaptureClient input = null;
        try
        {
            devices.GetDefaultAudioEndpoint(0, 1, out device);
            device.GetId(out string id);
            var iid = typeof(IAudioClient).GUID;
            device.Activate(ref iid, 23, IntPtr.Zero, out client);
            client.GetMixFormat(out IntPtr format);
            Decoder decoder;
            try
            {
                decoder = new Decoder(format);
                const int Loopback = 0x20000;
                client.Initialize(0, Loopback, 1000000, 0, format, IntPtr.Zero); // Shared, 100 ms
            }
            finally { Marshal.FreeCoTaskMem(format); }
            iid = typeof(IAudioCaptureClient).GUID;
            client.GetService(ref iid, out input);
            if (disposed) return;
            client.Start();
            try
            {
                snapshot = Silence;
                var checkDevice = Stopwatch.StartNew();
                var lastPacket = Stopwatch.StartNew();
                while (!Stopped(25))
                {
                    if (checkDevice.ElapsedMilliseconds >= 1000)
                    {
                        if (DefaultId(devices) != id) return;
                        checkDevice.Restart();
                    }
                    bool received = false;
                    while (!disposed)
                    {
                        input.GetNextPacketSize(out int pending);
                        if (pending == 0) break;
                        input.GetBuffer(out IntPtr data, out int frames, out int flags, IntPtr.Zero, IntPtr.Zero);
                        if (frames == 0) break;
                        try { decoder.Push(data, frames, flags); }
                        finally { input.ReleaseBuffer(frames); }
                        received = true;
                    }
                    if (received)
                    {
                        lastPacket.Restart();
                        snapshot = decoder.Analysis.Levels();
                    }
                    else if (snapshot != Silence && lastPacket.ElapsedMilliseconds >= 100)
                    {
                        // Loopback may stop delivering packets altogether when playback stops.
                        decoder.Analysis.Reset();
                        snapshot = Silence;
                    }
                }
            }
            finally { client.Stop(); }
        }
        finally
        {
            snapshot = null;
            if (input != null) Marshal.ReleaseComObject(input);
            if (client != null) Marshal.ReleaseComObject(client);
            if (device != null) Marshal.ReleaseComObject(device);
            Marshal.ReleaseComObject(devices);
        }
    }

    sealed class Decoder
    {
        public readonly Analyzer Analysis;
        readonly int channels, stride, width;
        readonly bool floating;
        byte[] buffer = Array.Empty<byte>();

        public Decoder(IntPtr format)
        {
            // WAVEFORMATEX, optionally extended with the WAVEFORMATEXTENSIBLE subtype.
            int tag = (ushort)Marshal.ReadInt16(format);
            channels = Marshal.ReadInt16(format, 2);
            int rate = Marshal.ReadInt32(format, 4);
            stride = Marshal.ReadInt16(format, 12);
            int bits = Marshal.ReadInt16(format, 14);
            if (tag == 0xfffe && Marshal.ReadInt16(format, 16) >= 22)
            {
                var subtype = Marshal.PtrToStructure<Guid>(IntPtr.Add(format, 24));
                if (subtype == new Guid("00000003-0000-0010-8000-00AA00389B71")) tag = 3;
                if (subtype == new Guid("00000001-0000-0010-8000-00AA00389B71")) tag = 1;
            }
            floating = tag == 3 && bits == 32;
            bool pcm = tag == 1 && (bits == 16 || bits == 24 || bits == 32);
            width = bits / 8;
            if ((!floating && !pcm) || channels < 1 || stride != channels * width || rate < 8000 || rate > 384000)
                throw new NotSupportedException("Unsupported playback mix format.");
            Analysis = new Analyzer(rate);
        }

        public void Push(IntPtr data, int frames, int flags)
        {
            if ((flags & 1) != 0) Analysis.Reset(); // DATA_DISCONTINUITY
            if ((flags & 2) != 0) // SILENT: data may be null.
            {
                for (int i = 0; i < frames; i++) Analysis.Add(0);
                return;
            }
            int length = checked(frames * stride);
            if (buffer.Length < length) buffer = new byte[length];
            Marshal.Copy(data, buffer, 0, length);
            for (int frame = 0; frame < length; frame += stride)
            {
                double sum = 0;
                for (int p = frame; p < frame + stride; p += width)
                {
                    if (floating) sum += BitConverter.ToSingle(buffer, p);
                    else if (width == 2) sum += BitConverter.ToInt16(buffer, p) / 32768.0;
                    else if (width == 4) sum += BitConverter.ToInt32(buffer, p) / 2147483648.0;
                    else sum += (buffer[p] << 8 | buffer[p+1] << 16 | buffer[p+2] << 24) / 2147483648.0;
                }
                Analysis.Add(sum / channels);
            }
        }
    }

    internal sealed class Analyzer
    {
        readonly int size;
        readonly double[] samples, window, real, imag, cos, sin;
        readonly int[] reversed, band;
        int next, active;

        public Analyzer(int rate)
        {
            // Keep bins <= 6 Hz apart to resolve adjacent bass bars (8192 points at 48 kHz).
            size = 1024;
            while (size * 6 < rate) size *= 2;
            samples = new double[size]; window = new double[size];
            real = new double[size]; imag = new double[size];
            cos = new double[size/2]; sin = new double[size/2];
            reversed = new int[size]; band = new int[size/2];
            for (int i = 0; i < size; i++)
            {
                double phase = 2 * Math.PI * i / size;
                // Periodic Hann window including single-sided amplitude normalization.
                window[i] = 2 * (1 - Math.Cos(phase)) / size;
                reversed[i] = (reversed[i >> 1] >> 1) | ((i & 1) * (size / 2));
                if (i >= size/2) continue;
                cos[i] = Math.Cos(phase);
                sin[i] = -Math.Sin(phase);
                double hz = (double)i * rate / size;
                // Quarter octaves centered on the EQ knots, then three bars up to 20 kHz.
                band[i] = hz < 28.66 || hz > 20000 ? -1 : (int)Math.Round(hz <= 16000
                    ? 20 + 4 * Math.Log(hz / 1000, 2)
                    : 36 + 3 * Math.Log(hz / 16000, 1.25));
            }
        }

        public void Reset()
        {
            Array.Clear(samples, 0, size);
            active = 0;
        }

        public void Add(double sample)
        {
            if (double.IsNaN(sample) || double.IsInfinity(sample)) sample = 0;
            if (samples[next] != 0) active--;
            if (sample != 0) active++;
            samples[next] = sample;
            next = (next + 1) & (size - 1);
        }

        public float[] Levels()
        {
            if (active == 0) return Silence;
            for (int i = 0; i < size; i++)
            {
                real[reversed[i]] = samples[(next + i) & (size - 1)] * window[i];
                imag[i] = 0;
            }
            // In-place radix-2 FFT with precomputed twiddle factors.
            for (int half = 1; half < size; half *= 2)
            {
                int step = size / (2 * half);
                for (int start = 0; start < size; start += 2 * half)
                for (int a = start, k = 0; a < start + half; a++, k += step)
                {
                    int b = a + half;
                    double x = real[b] * cos[k] - imag[b] * sin[k];
                    double y = real[b] * sin[k] + imag[b] * cos[k];
                    real[b] = real[a] - x; imag[b] = imag[a] - y;
                    real[a] += x; imag[a] += y;
                }
            }
            var levels = new float[Count];
            for (int i = 1; i < band.Length; i++)
            {
                int bar = band[i];
                if (bar < 0) continue;
                double power = real[i] * real[i] + imag[i] * imag[i];
                if (power > levels[bar]) levels[bar] = (float)Math.Min(1, power);
            }
            // Peak bin per band, mapped from -72..0 dBFS to 0..1.
            for (int i = 0; i < Count; i++)
                if (levels[i] > 0) levels[i] = (float)Math.Max(0, 1 + 10 * Math.Log10(levels[i]) / 72);
            return levels;
        }
    }

    // Only the required leading COM slots are declared, in native vtable order.
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    class DeviceEnumerator { }

    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDeviceEnumerator
    {
        void EnumAudioEndpoints(int flow, int state, out IntPtr devices);
        void GetDefaultAudioEndpoint(int flow, int role, out IMMDevice device);
    }

    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDevice
    {
        void Activate(ref Guid iid, int context, IntPtr parameters, out IAudioClient client);
        void OpenPropertyStore(int access, out IntPtr store);
        void GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
    }

    [ComImport, Guid("1CB9AD4C-DBFA-4C32-B178-C2F568A703B2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioClient
    {
        void Initialize(int mode, int flags, long duration, long periodicity, IntPtr format, IntPtr session);
        void GetBufferSize(out int frames);
        void GetStreamLatency(out long latency);
        void GetCurrentPadding(out int frames);
        void IsFormatSupported(int mode, IntPtr format, out IntPtr closest);
        void GetMixFormat(out IntPtr format);
        void GetDevicePeriod(out long normal, out long minimum);
        void Start();
        void Stop();
        void Reset();
        void SetEventHandle(IntPtr handle);
        void GetService(ref Guid iid, out IAudioCaptureClient capture);
    }

    [ComImport, Guid("C8ADBD64-E71E-48A0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioCaptureClient
    {
        void GetBuffer(out IntPtr data, out int frames, out int flags, IntPtr position, IntPtr time);
        void ReleaseBuffer(int frames);
        void GetNextPacketSize(out int frames);
    }
}

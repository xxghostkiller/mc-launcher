// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using System.Xml.Linq;

internal sealed class CityResult
{
    public int Frames, Over200;
    public double AverageFps, Low1Fps, P95Ms, P99Ms;
    public string Scale;

    internal void Save(string home, DateTime markerUtc)
    {
        var xml = new XElement("result",
            new XElement("source", "F8 native presents"), new XElement("durationSeconds", 60),
            new XElement("markerUtc", markerUtc.ToString("o", CultureInfo.InvariantCulture)),
            new XElement("scale", Scale), new XElement("frames", Frames), new XElement("over200", Over200),
            new XElement("averageFps", AverageFps), new XElement("low1Fps", Low1Fps),
            new XElement("p95Ms", P95Ms), new XElement("p99Ms", P99Ms));
        string file = Path.Combine(home, "last-result.xml"), temp = file + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try {
            xml.Save(temp);
            if (File.Exists(file)) File.Replace(temp, file, null); else File.Move(temp, file);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }
}

// The emulator creates a fresh interval file at its first successful native
// Present. Its next records are integer microseconds since the preceding one.
// Sample boundaries come exclusively from those records, including long stalls.
internal sealed class CityFrameWindow
{
    const long DurationUs = 60000000;
    readonly long begin, end;
    readonly List<long> latencies = new List<long>();
    long elapsed, number;
    bool header, digits, carriageReturn;
    int frames;
    public bool Complete { get { return header && elapsed >= end; } }

    internal CityFrameWindow(long markerOffsetUs)
    {
        if (markerOffsetUs < 0) throw new InvalidDataException("The F8 marker precedes the first native frame.");
        begin = markerOffsetUs; end = checked(begin + DurationUs);
    }

    internal void Feed(byte[] bytes, int length)
    {
        for (int i = 0; i < length && !Complete; i++) {
            byte ch = bytes[i];
            if (ch == 10 && digits) {
                if (!header) {
                    if (number != 0) throw new InvalidDataException("This emulator uses a different frame log format.");
                    header = true;
                } else {
                    long next = checked(elapsed + number);
                    if (next > begin && elapsed < end) latencies.Add(number);
                    if (next > begin && next <= end) frames++;
                    elapsed = next;
                }
                number = 0; digits = false; carriageReturn = false;
            } else if (ch == 13 && digits && !carriageReturn) {
                carriageReturn = true;
            } else if (ch >= 48 && ch <= 57 && !carriageReturn) {
                digits = true; number = checked(number * 10 + ch - 48);
            } else {
                throw new InvalidDataException("The emulator's native frame log is unreadable.");
            }
        }
    }

    internal CityResult Result(string scale)
    {
        if (!Complete || latencies.Count == 0) throw new InvalidOperationException("A full minute of native frame intervals is required.");
        latencies.Sort();
        int count = latencies.Count, tail = (int)Math.Ceiling(count * .01), severe = 0;
        double slowSum = 0;
        for (int i = count - tail; i < count; i++) slowSum += latencies[i];
        foreach (long n in latencies) if (n > 200000) severe++;
        return new CityResult { Frames = frames, AverageFps = frames / 60.0,
            Low1Fps = 1000000.0 * tail / slowSum, P95Ms = latencies[(int)Math.Ceiling(.95 * count) - 1] / 1000.0,
            P99Ms = latencies[(int)Math.Ceiling(.99 * count) - 1] / 1000.0, Over200 = severe, Scale = scale };
    }
}

internal sealed class CityRecording : NativeWindow, IDisposable
{
    const int HotkeyId = 0x2741;
    [DllImport("user32.dll", SetLastError = true)] static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr hwnd, int id);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern int GetMessageTime();
    [DllImport("kernel32.dll")] static extern uint GetTickCount();
    readonly Timer timer = new Timer { Interval = 500 };
    readonly Stopwatch clock = Stopwatch.StartNew();
    readonly DateTime started = DateTime.UtcNow;
    readonly string home, raw, scale;
    readonly Action<string> status;
    readonly Action<CityResult, string> finished;
    readonly byte[] buffer = new byte[65536];
    Process game;
    FileStream stream;
    CityFrameWindow window;
    DateTime marker;
    TimeSpan markedAt;
    bool done;
    public bool Armed { get; private set; }
    public bool GameRunning { get { return game != null && !game.HasExited; } }

    CityRecording(string home, string scale, Action<string> status, Action<CityResult,string> finished)
    {
        this.home = home; this.scale = scale; this.status = status; this.finished = finished;
        string folder = Path.Combine(home, "recordings");
        Directory.CreateDirectory(folder);
        // Do not pre-create this file. Creation time is the first-present time
        // anchor. A unique name also avoids Windows creation-time tunneling.
        raw = Path.Combine(folder, Guid.NewGuid().ToString("N") + ".frames");
        CreateHandle(new CreateParams { Caption = "MC Launcher F8", Parent = new IntPtr(-3) });
        Armed = RegisterHotKey(Handle, HotkeyId, 0x4000, 0x77);
        timer.Tick += Tick;
    }

    public static CityRecording Start(ProcessStartInfo plan, string home, string scale, Action<string> status, Action<CityResult,string> finished)
    {
        var recorder = new CityRecording(home, scale, status, finished);
        try {
            if (recorder.Armed) plan.EnvironmentVariables["VICTORY_NATIVE_FRAME_TIMES"] = recorder.raw;
            recorder.game = DensePreset.Start(plan);
            if (recorder.game == null) throw new InvalidOperationException("Windows did not start the emulator.");
            recorder.timer.Start();
            if (recorder.Armed) status("Drive until traffic and streaming settle, then press F8 in the game to record one minute.");
            return recorder;
        } catch { recorder.Dispose(); throw; }
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x0312 && m.WParam.ToInt32() == HotkeyId && !done && window == null && game != null) {
            uint pid;
            GetWindowThreadProcessId(GetForegroundWindow(), out pid);
            if (pid == (uint)game.Id) {
                try {
                    if (!File.Exists(raw)) {
                        status("No native frames yet. Try F8 once the game is visible. Builds without native-frame logging can share a manual result.");
                    } else {
                        // GetMessageTime records the key event, even if UI dispatch
                        // was delayed. Limit wall-clock jumps relative to monotonic
                        // time; an uncertain origin must not become a public score.
                        TimeSpan eventAge = TimeSpan.FromMilliseconds(unchecked(GetTickCount() - (uint)GetMessageTime()));
                        DateTime now = DateTime.UtcNow;
                        if (Math.Abs(((now - started) - clock.Elapsed).TotalSeconds) > 1)
                            throw new InvalidDataException("The system clock changed during launch. The frame window cannot be aligned.");
                        marker = now - eventAge;
                        window = new CityFrameWindow((marker - File.GetCreationTimeUtc(raw)).Ticks / 10);
                        markedAt = clock.Elapsed - eventAge;
                        stream = new FileStream(raw, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                        status("Recording 60 seconds. Keep driving until you hear the finish sound.");
                        System.Media.SystemSounds.Asterisk.Play();
                    }
                } catch (Exception e) { Finish(null, e.Message); }
            }
        }
        base.WndProc(ref m);
    }

    void Tick(object sender, EventArgs args)
    {
        if (done) return;
        try {
            if (!Armed) { Finish(null, "The emulator started. F8 belongs to another app, so recording is unavailable for this run."); return; }
            bool running = GameRunning;
            if (window == null) {
                if (!running) Finish(null, "The emulator closed before an F8 capture started.");
                else if (clock.Elapsed.TotalHours >= 1) Finish(null, "The F8 recorder timed out. You can keep playing.");
                return;
            }
            // Read in bounded chunks while the game writes batches. A partial
            // line is kept until a newline arrives, including across flushes.
            int bytes;
            int processed = 0;
            while (processed < 1024 * 1024 && !window.Complete && (bytes = stream.Read(buffer, 0, buffer.Length)) > 0) {
                window.Feed(buffer, bytes); processed += bytes;
            }
            if (window.Complete) {
                var result = window.Result(scale); result.Save(home, marker);
                System.Media.SystemSounds.Exclamation.Play();
                Finish(result, "Your 60-second result is ready to preview. You can keep playing.");
            } else if (!running && stream.Position >= stream.Length)
                Finish(null, "The game closed before a full minute of frame timings was available.");
            else if ((clock.Elapsed - markedAt).TotalMinutes > 3)
                Finish(null, "The emulator stopped supplying frame timings before the minute was complete.");
        } catch (Exception e) { Finish(null, "The recording could not be completed. " + e.Message); }
    }

    void ReleaseCapture()
    {
        timer.Stop();
        if (Armed) { UnregisterHotKey(Handle, HotkeyId); Armed = false; }
        if (stream != null) { stream.Dispose(); stream = null; }
        if (Handle != IntPtr.Zero) DestroyHandle();
    }

    void Finish(CityResult result, string message)
    {
        if (done) return;
        done = true; ReleaseCapture();
        if (result != null) {
            // The producer still owns its write handle. Windows either marks
            // our unique raw file for deletion at final close or refuses it.
            // In the latter case it remains under the user's private app data.
            try { File.Delete(raw); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        finished(result, message);
    }

    public void Dispose()
    {
        done = true; ReleaseCapture(); timer.Dispose();
        if (game != null) { game.Dispose(); game = null; }
    }
}

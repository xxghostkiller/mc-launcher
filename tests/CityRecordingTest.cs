// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;
using System.Xml.Linq;

internal static class CityRecordingTest
{
    static void Check(bool ok) { if (!ok) throw new Exception("Capture assertion failed."); }
    static void Add(CityFrameWindow w, string text)
    {
        byte[] bytes = Encoding.ASCII.GetBytes(text); w.Feed(bytes, bytes.Length);
    }
    [STAThread]
    static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "fake") return 0;
        // A marker inside a 500ms frame, an overlapping end interval, and
        // an incomplete line while a 64-present packet is being written.
        var w = new CityFrameWindow(250000); Add(w, "0\n500"); Add(w, "000\r\n");
        for (int i = 0; i < 119; i++) Add(w, "500000\n");
        Check(!w.Complete);
        Add(w, "500000"); Check(!w.Complete); Add(w, "\n");
        var r = w.Result("0.5");
        Check(r.Frames == 120 && r.AverageFps == 2.0 && r.Low1Fps == 2.0 && r.Over200 == 121);
        Check(r.P95Ms == 500 && r.P99Ms == 500 && r.Scale == "0.5");
        // One long valid interval spans the entire window with no present inside.
        w = new CityFrameWindow(1); Add(w, "0\n70000000\n"); r = w.Result("0.4");
        Check(r.Frames == 0 && r.Over200 == 1 && r.P99Ms == 70000 && r.Low1Fps > 0);
        bool caught = false;
        try { Add(new CityFrameWindow(0), "17\n"); } catch (InvalidDataException) { caught = true; }
        Check(caught);
        caught = false;
        try { Add(new CityFrameWindow(0), "0\n3!!!\n"); } catch (InvalidDataException) { caught = true; }
        Check(caught);
        caught = false;
        try { w = new CityFrameWindow(0); Add(w, "0\n12345\n"); w.Result("0.4"); } catch (InvalidOperationException) { caught = true; }
        Check(caught);
        string home = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "mc-f8-qa-" + Guid.NewGuid().ToString("N"))).FullName;
        r.Save(home, DateTime.UtcNow);
        Check((string)XElement.Load(Path.Combine(home,"last-result.xml")).Element("frames") == "0");
        // Real RegisterHotKey and game child, but no GPU, guest or keyboard input.
        CityResult exited = null; string finalMessage = null;
        var plan = new ProcessStartInfo(Application.ExecutablePath, "fake") { UseShellExecute = false };
        using (var recorder = CityRecording.Start(plan, home, "0.4", delegate { }, delegate(CityResult x,string why) { exited = x; finalMessage = why; })) {
            var deadline = Stopwatch.StartNew();
            while (deadline.ElapsedMilliseconds < 5000 && finalMessage == null) { Application.DoEvents(); System.Threading.Thread.Sleep(10); }
        }
        Check(finalMessage != null && exited == null);
        Check((string)XElement.Load(Path.Combine(home,"last-result.xml")).Element("frames") == "0");
        Console.WriteLine("PASS boundary overlap, native lows, percentiles, frame counter, truncated/malformed streams, output schema, hotkey release and early process exit.");
        if (args.Length == 2) {
            decimal offset = Decimal.Parse(args[1],CultureInfo.InvariantCulture);
            w = new CityFrameWindow((long)offset); byte[] b = File.ReadAllBytes(args[0]); w.Feed(b,b.Length);
            r = w.Result("0.4");
            Check(r.Frames==663 && Math.Abs(r.AverageFps-11.05)<1e-7 && Math.Abs(r.Low1Fps-3.8053)<0.0001);
            Check(r.P95Ms==161.684 && r.P99Ms==214.612 && r.Over200==8);
            Console.WriteLine("PASS archived manual F8 matched 663 native presents, 11.05 FPS, 3.8053 FPS 1% low, 161.684/214.612ms P95/P99, 8 >200ms.");
        }
        return 0;
    }
}

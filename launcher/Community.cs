// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using System.Xml;
using System.Xml.Linq;

internal static class Community
{
    const string Repo = "https://github.com/xxghostkiller/mc-launcher";
    internal const string ResultsUrl = Repo + "/issues?q=is%3Aissue%20label%3Abenchmark";
    const int FileLimit = 65536;
    static readonly CultureInfo Invariant = CultureInfo.InvariantCulture;

    internal sealed class Result
    {
        internal double Average, Low;
        internal string Scale, Source, Rendering, Detail, When;
    }

    internal sealed class Draft
    {
        internal string Title, Body, Url;
    }

    static string N(double n) { return n.ToString("0.####", Invariant); }

    static double Positive(string text, string field, bool localized)
    {
        double n;
        const NumberStyles style = NumberStyles.AllowDecimalPoint;
        if ((!double.TryParse(text, style, Invariant, out n) &&
             !(localized && double.TryParse(text, style, CultureInfo.CurrentCulture, out n)))
            || double.IsNaN(n) || double.IsInfinity(n) || n <= 0 || n > 100000 || N(n) == "0")
            throw new FormatException("Enter a positive number for " + field + ".");
        return n;
    }

    static string Percent(string scale)
    {
        if (scale == "0.4") return "40%";
        if (scale == "0.5") return "50%";
        throw new FormatException("This result needs a 40% or 50% render scale.");
    }

    static string Detail(string frames, string duration, string p95, string p99, string over)
    {
        var items = new List<string>();
        int f, s, spikes;
        if (Int32.TryParse(frames, out f) && f >= 0) items.Add(f.ToString(Invariant) + " native presents");
        if (Int32.TryParse(duration, out s) && s > 0 && s <= 3600) items.Add(s + " seconds");
        double a, b;
        if (Double.TryParse(p95, NumberStyles.AllowDecimalPoint, Invariant, out a) && a > 0 && a <= 3600000)
            items.Add("P95 " + N(a) + " ms");
        if (Double.TryParse(p99, NumberStyles.AllowDecimalPoint, Invariant, out b) && b > 0 && b <= 3600000)
            items.Add("P99 " + N(b) + " ms");
        if (Int32.TryParse(over, out spikes) && spikes >= 0) items.Add(spikes.ToString(Invariant) + " frames over 200 ms");
        return String.Join(" · ", items);
    }

    internal static Result ReadLocal(string file)
    {
        if (new FileInfo(file).Length > FileLimit) throw new FormatException("The saved F8 report is too large.");
        XElement x;
        var opts = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, MaxCharactersInDocument = FileLimit };
        using (var reader = XmlReader.Create(file, opts)) x = XElement.Load(reader);
        if (x.Name != "result") throw new FormatException("Unrecognized F8 report.");
        Func<string,string> get = key => (string)x.Element(key);
        int frames;
        double recordedAverage;
        if (get("source") != "F8 native presents" || get("durationSeconds") != "60" ||
            !Int32.TryParse(get("frames"), out frames) || frames < 0 ||
            !Double.TryParse(get("averageFps"), NumberStyles.AllowDecimalPoint, Invariant, out recordedAverage) ||
            Math.Abs(recordedAverage - frames / 60.0) > 0.00005 || Double.IsNaN(recordedAverage))
            throw new FormatException("Choose a completed 60-second native F8 recording.");
        var r = new Result { Average = frames / 60.0, Low = Positive(get("low1Fps"), "1% low", false),
            Scale = get("scale"), Source = "MC Nightshift F8 recording", Rendering = "PC FidelityFX requested · Frame generation off requested",
            Detail = Detail(get("frames"),get("durationSeconds"),get("p95Ms"),get("p99Ms"),get("over200")),
            When = File.GetLastWriteTime(file).ToString("g") };
        Percent(r.Scale);
        return r;
    }

    static IDictionary<string,object> Dict(object o)
    {
        var values = o as IDictionary<string,object>;
        if (values == null) throw new FormatException("Choose a completed Dense Trial dense-f8.json report.");
        return values;
    }
    static object Get(IDictionary<string,object> o, string k) { object v; return o.TryGetValue(k,out v) ? v : null; }
    static string Field(IDictionary<string,object> o, string k) { return Convert.ToString(Get(o,k), Invariant); }
    static int[] Dimensions(object value)
    {
        var a = value as object[];
        var d = new int[2];
        if (a == null || a.Length != 2) throw new FormatException("The report is missing its actual image size.");
        for (int i = 0; i < 2; i++)
            if (!Int32.TryParse(Convert.ToString(a[i],Invariant),out d[i]) || d[i] <= 0 || d[i] > 16384)
                throw new FormatException("The report contains an invalid image size.");
        return d;
    }

    internal static Result ReadDense(string file)
    {
        if (new FileInfo(file).Length > FileLimit) throw new FormatException("Choose the small dense-f8.json summary.");
        var js = new JavaScriptSerializer { MaxJsonLength = FileLimit, RecursionLimit = 16 };
        var data = Dict(js.DeserializeObject(File.ReadAllText(file)));
        var stats = Dict(Get(data,"stats")); var render = Dict(Get(data,"rendering"));
        int frames;
        if (!Int32.TryParse(Field(stats,"presents"), out frames) || frames <= 0)
            throw new FormatException("Choose a Dense Trial report with recorded native presents.");
        if (Field(render,"actual") != "PC FidelityFX" || Field(render,"frameGeneration") != "0" ||
            Field(render,"fidelityFxFrameGeneration") != "0") throw new FormatException("This board accepts native PC FidelityFX captures with frame generation off.");
        var input = Dimensions(Get(render,"input")); var output = Dimensions(Get(render,"output"));
        string scale = null;
        foreach (int pct in new [] {40,50})
            if (input[0]*100 == output[0]*pct && input[1]*100 == output[1]*pct) scale = pct == 40 ? "0.4" : "0.5";
        Percent(scale);
        return new Result { Average=Positive(Field(stats,"averageNativeFps"),"average FPS",false),
            Low=Positive(Field(stats,"low1Fps"),"1% low",false), Scale=scale, Source="Dense Trial F8 recording",
            Rendering="PC FidelityFX " + input[0] + "×" + input[1] + " → " + output[0] + "×" + output[1] + " · Frame generation off",
            Detail=Detail(Field(stats,"presents"),null,Field(stats,"p95Ms"),Field(stats,"p99Ms"),Field(stats,"over200")),
            When=File.GetLastWriteTime(file).ToString("g") };
    }

    static bool Plain(FileSystemInfo item) { return (item.Attributes & FileAttributes.ReparsePoint) == 0; }

    internal static Result LatestDense(string root)
    {
        var parent = new DirectoryInfo(root);
        var reports = new List<FileInfo>();
        if (parent.Exists && Plain(parent)) foreach (var group in parent.EnumerateDirectories()) {
            if (!Plain(group) || !Regex.IsMatch(group.Name, "^[a-fA-F0-9]{32}$")) continue;
            foreach (var session in group.EnumerateDirectories()) {
                if (!Plain(session) || !Regex.IsMatch(session.Name, @"^\d{8}-\d{6}-[a-fA-F0-9]{8}$")) continue;
                var f = new FileInfo(Path.Combine(session.FullName,"dense-f8.json"));
                if (f.Exists && Plain(f) && f.Length <= FileLimit) reports.Add(f);
            }
        }
        foreach (var f in reports.OrderByDescending(x=>x.LastWriteTimeUtc)) {
            try { return ReadDense(f.FullName); }
            catch (Exception e) { if (!(e is FormatException || e is ArgumentException || e is InvalidOperationException || e is IOException)) throw; }
        }
        throw new FormatException("No completed Dense Trial drive was found. Import a dense-f8.json report or enter your numbers.");
    }

    static string Note(string value, int max)
    {
        var s = (value ?? "").Trim();
        if (s.Length > max || Regex.IsMatch(s, @"[\\@\x00-\x1f\x7f`<>\[\]#%]|[A-Za-z]:|~[/\\]|(^|\s)/\S|\S/\S"))
            throw new FormatException("Use a short hardware or scene description. Leave out paths, links, usernames, and line breaks.");
        return s;
    }

    internal static Result Manual(string average, string low, string scale)
    {
        Percent(scale);
        return new Result { Average=Positive(average,"average FPS",true), Low=String.IsNullOrWhiteSpace(low) ? Double.NaN : Positive(low,"1% low",true), Scale=scale,
            Source="Player-entered native FPS", Rendering="Frame generation off (player reported)" };
    }

    internal static Draft MakeDraft(Result r, string hardware, string scene)
    {
        hardware = Note(hardware,110); scene = Note(scene,80);
        var d = new Draft { Title = "MC Nightshift · " + N(r.Average) + " native FPS at " + Percent(r.Scale) + " scale" };
        var lines = new List<string> {
            r.Source, "", "Average native FPS — " + N(r.Average), Double.IsNaN(r.Low) ? null : "1% low FPS — " + N(r.Low),
            "Render scale — " + Percent(r.Scale), r.Rendering
        };
        if (!String.IsNullOrEmpty(r.Detail)) lines.Add(r.Detail);
        if (hardware.Length > 0) lines.Add("Hardware — " + hardware);
        if (scene.Length > 0) lines.Add("Scene — " + scene);
        d.Body = String.Join("\n",lines.Where(s=>s!=null));
        d.Url = Repo + "/issues/new?template=benchmark.md&labels=benchmark&title=" + Uri.EscapeDataString(d.Title)
              + "&body=" + Uri.EscapeDataString(d.Body);
        if (d.Url.Length > 1950) throw new FormatException("Shorten your optional descriptions so the draft fits in a browser link.");
        return d;
    }

    internal static void ShowResult(IWin32Window owner, string home, string selectedScale)
    {
        using (var f = new Form { Text="MC Nightshift · Share a drive", StartPosition=FormStartPosition.CenterParent,
            Font=new Font("Segoe UI",9F), MinimumSize=new Size(490,540), ClientSize=new Size(580,590),
            MinimizeBox=false, ShowInTaskbar=false }) {
            var grid = new TableLayoutPanel { Dock=DockStyle.Fill, Padding=new Padding(12), ColumnCount=2, RowCount=10 };
            grid.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize)); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
            for (int i=0; i<10; i++) grid.RowStyles.Add(i==7 ? new RowStyle(SizeType.Percent,100) : new RowStyle(SizeType.AutoSize));
            f.Controls.Add(grid);
            Func<string,Label> label = s=> new Label { Text=s, AutoSize=true, Margin=new Padding(3,6,6,3), UseMnemonic=false };
            Action<Control,int> wide = (c,row)=> { grid.Controls.Add(c,0,row); grid.SetColumnSpan(c,2); };
            var status=label(""); status.MaximumSize=new Size(495,0); wide(status,0);
            var tools=new FlowLayoutPanel { AutoSize=true, Dock=DockStyle.Fill };
            var manual=new Button { Text="Enter numbers", AutoSize=true };
            var latest=new Button { Text="Last launcher F8", AutoSize=true };
            var dense=new Button { Text="Last Dense Trial F8", AutoSize=true };
            var import=new Button { Text="Import Dense Trial F8…", AutoSize=true };
            bool hasProfile = File.Exists(Path.Combine(home,"dense-profile.txt"));
            tools.Controls.Add(manual); tools.Controls.Add(latest); if (hasProfile) tools.Controls.Add(dense); tools.Controls.Add(import);
            wide(tools,1);
            var avg=new TextBox { MaxLength=12, Width=72 }; var low=new TextBox { MaxLength=12,Width=72 };
            var scale=new ComboBox { DropDownStyle=ComboBoxStyle.DropDownList,Width=69 };
            scale.Items.AddRange(new object[]{"40%","50%"}); scale.SelectedIndex=selectedScale=="0.5"?1:0;
            var numbers=new FlowLayoutPanel { Dock=DockStyle.Fill,AutoSize=true };
            numbers.Controls.Add(label("Avg FPS")); numbers.Controls.Add(avg); numbers.Controls.Add(label("1% low (optional)")); numbers.Controls.Add(low);
            numbers.Controls.Add(label("Scale")); numbers.Controls.Add(scale); wide(numbers,2);
            var rig=new TextBox { Dock=DockStyle.Fill, MaxLength=110 }; var scene=new TextBox { Dock=DockStyle.Fill, MaxLength=80 };
            grid.Controls.Add(label("Hardware (optional)"),0,3); grid.Controls.Add(rig,1,3);
            grid.Controls.Add(label("Scene (optional)"),0,4); grid.Controls.Add(scene,1,4);
            wide(label("Preview of GitHub title and body"),5);
            var heading=new TextBox { ReadOnly=true, Dock=DockStyle.Fill }; wide(heading,6);
            var body=new TextBox { ReadOnly=true, Multiline=true, ScrollBars=ScrollBars.Vertical, Dock=DockStyle.Fill }; wide(body,7);
            var advice=label("GitHub receives this preview when you open the draft. Use “Create” on GitHub to post publicly under your account.");
            advice.MaximumSize=new Size(500,0); wide(advice,8);
            var open=new Button { Text="Open GitHub draft", AutoSize=true }; wide(open,9); open.Anchor=AnchorStyles.Right;
            Draft draft=null; Result recorded=null; bool loading=false;
            Action refresh=delegate {
                if (loading) return;
                try {
                    var res=recorded ?? Manual(avg.Text.Trim(),low.Text.Trim(),scale.SelectedIndex==1?"0.5":"0.4");
                    draft=MakeDraft(res,rig.Text,scene.Text); heading.Text=draft.Title; body.Text=draft.Body.Replace("\n",Environment.NewLine);
                    open.Enabled=true;
                } catch (FormatException e) { draft=null; heading.Clear(); body.Text=e.Message; open.Enabled=false; }
            };
            Action<Result> load=r=> {
                loading=true; recorded=r;
                if (r!=null) { avg.Text=N(r.Average); low.Text=N(r.Low); scale.SelectedIndex=r.Scale=="0.5"?1:0; }
                avg.ReadOnly=low.ReadOnly=r!=null; scale.Enabled=r==null;
                status.Text=r==null?"Enter your average FPS with frame generation off. Leave 1% low blank if you didn’t measure it."
                    :r.Source+" · saved " + r.When;
                loading=false; refresh();
            };
            Action<Func<Result>> read=action=> {
                try { load(action()); } catch (Exception e) {
                    MessageBox.Show(f, e is FormatException ? e.Message : "Couldn't read that result. Try another completed report or enter your numbers.",
                        "Share a drive", MessageBoxButtons.OK,MessageBoxIcon.Information);
                }
            };
            string local=Path.Combine(home,"last-result.xml"); latest.Enabled=File.Exists(local);
            manual.Click+=delegate { load(null); avg.Focus(); };
            latest.Click+=delegate { read(()=>ReadLocal(local)); };
            dense.Click+=delegate { read(()=>LatestDense(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                @"VIctoryUnified\Maximum-Dense-Checkpoint\sessions\candidate"))); };
            import.Click+=delegate {
                using (var fd=new OpenFileDialog { Title="Choose a completed Dense Trial F8 report", Filter="Dense Trial F8 report|dense-f8.json", CheckFileExists=true })
                    if (fd.ShowDialog(f)==DialogResult.OK) read(()=>ReadDense(fd.FileName));
            };
            foreach (var edit in new [] { avg,low,rig,scene }) edit.TextChanged+=delegate { refresh(); };
            scale.SelectedIndexChanged+=delegate { refresh(); };
            open.Click+=delegate {
                if (draft==null) return;
                try { using (Process.Start(new ProcessStartInfo(draft.Url) { UseShellExecute=true })) { } }
                catch { MessageBox.Show(f,"Couldn't open your browser. Check the default browser in Windows settings.","Share a drive"); }
            };
            load(null);
            if (latest.Enabled) {
                try { load(ReadLocal(local)); } catch { status.Text="Saved result unavailable. Enter native FPS or import a completed report."; }
            }
            NightshiftLook.Style(f);
            f.ShowDialog(owner);
        }
    }
}

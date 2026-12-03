// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
using System.Xml;
using System.Xml.Linq;

internal sealed class Launcher : Form
{
    static readonly FileRole[] Roles = { FileRole.Emulator, FileRole.Game, FileRole.Provider };
    static readonly string[] Keys = { "emulator", "game", "provider" };
    static readonly string[] Titles = { "Emulator", "Game", "FidelityFX upscaler" };
    static readonly string[] Hints = {
        "Download the Nightshift ZIP, use Extract All, then open the launcher in the extracted folder.",
        "Choose your complete Xbox Series game folder. Keep game_scarlett_master.exe and its data files together.",
        "Save the AMD file, then use Pick file to select amd_fidelityfx_upscaler_dx12.dll from Downloads."
    };
    internal const string EmulatorDownload = "https://github.com/xxghostkiller/mc-launcher/releases/latest/download/MC-Launcher-Windows-x64.zip";
    internal const string ProviderDownload = "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll";
    internal const string GamePage = "https://www.rockstargames.com/VI";
    internal const string RuntimeDownload = "https://aka.ms/vc14/vc_redist.x64.exe";
    internal const string GuideUrl = "https://github.com/xxghostkiller/mc-launcher#first-time-setup";
    readonly string home, prefsFile, profile;
    readonly XElement prefs;
    bool damaged, editing, loading = true;
    string notice = "";
    CityRecording recording;
    Process profileProcess;
    readonly Timer sessionTimer = new Timer { Interval = 1500 };
    bool recordingPending;
    readonly string[] paths = new string[3];
    readonly Label[] rows = new Label[3];
    readonly Button[] folderButtons = new Button[3];
    readonly Label title = new Label(), status = new Label { Name = "StatusText" };
    readonly TableLayoutPanel setup = new TableLayoutPanel { Name = "SetupPanel" };
    readonly FlowLayoutPanel tableRow = new FlowLayoutPanel { Name = "TablesRow", AutoSize = true, Dock = DockStyle.Fill };
    readonly Label tableLabel = new Label { AutoSize = true, TextAlign = ContentAlignment.MiddleLeft, Margin = new Padding(0,8,5,3) };
    readonly Button pickTable = new Button { Name = "PickTables", Text = "Pick table file…", AutoSize = true };
    string selectedTables;
    readonly Button change = new Button { Name = "ChangeSetup", Text = "Change setup…", AutoSize = true };
    readonly Button play = new Button { Name = "PlayButton", Text = "&Play", AutoSize = true };
    readonly RadioButton forty = new RadioButton { Name = "Scale40", Text = "40% · Performance", AutoSize = true };
    readonly RadioButton fifty = new RadioButton { Name = "Scale50", Text = "50% · Sharper picture", AutoSize = true };
    readonly CheckBox capture = new CheckBox { Name = "CaptureCheck", Text = "Measure a 60-second drive with F8", AutoSize = true };
    readonly ToolTip tip = new ToolTip();

    internal Launcher(string settingsHome)
    {
        home = settingsHome;
        prefsFile = Path.Combine(home, "settings.xml");
        prefs = new XElement("settings");
        try {
            if (File.Exists(prefsFile)) {
                var saved = XElement.Load(prefsFile);
                if (saved.Name != "settings") throw new XmlException();
                prefs = saved;
            }
        } catch (XmlException) {
            damaged = true; notice = "Your settings could not be read. Your game saves are safe.";
        }
        var marker = Path.Combine(home, "dense-profile.txt");
        if (File.Exists(marker)) {
            var saved = File.ReadAllText(marker).Trim();
            if (File.Exists(saved)) profile = saved;
            else notice = "Your Dense Trial installation moved. Restore it or choose the files below.";
        }
        for (int i = 0; i < paths.Length; i++) paths[i] = (string)prefs.Element(Keys[i]) ?? "";
        selectedTables = (string)prefs.Element("bcpackTables");
        if (profile == null && String.IsNullOrEmpty(paths[0])) {
            var bundled = Path.Combine(Application.StartupPath, "victory-maximum-dense.exe");
            if (DensePreset.IsMatch(bundled)) paths[0] = bundled;
        }
        Text = "MC Nightshift"; Font = new Font("Segoe UI", 10F);
        Icon = System.Drawing.Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        StartPosition = FormStartPosition.CenterScreen; AutoScaleMode = AutoScaleMode.Font;
        FormBorderStyle = FormBorderStyle.FixedDialog; MaximizeBox = false;
        AutoSize = true; AutoSizeMode = AutoSizeMode.GrowAndShrink;
        var main = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, Padding = new Padding(18),
            ColumnCount = 1, GrowStyle = TableLayoutPanelGrowStyle.AddRows };
        main.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 570));
        Controls.Add(main);
        title.AutoSize = true; title.Font = new Font(Font.FontFamily, 12, FontStyle.Bold);
        main.Controls.Add(title, 0, 1);
        status.AutoSize = true; status.MaximumSize = new Size(552, 0);
        status.Margin = new Padding(3, 3, 3, 9); main.Controls.Add(status, 0, 2);
        setup.AutoSize = true; setup.Dock = DockStyle.Fill; setup.ColumnCount = 3;
        setup.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        setup.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        setup.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        main.Controls.Add(setup, 0, 3);
        if (profile == null) {
            for (int i = 0; i < Roles.Length; i++) AddFileRow(i);
            tableRow.Controls.Add(tableLabel); tableRow.Controls.Add(pickTable);
            var tableHelp = new LinkLabel { Text = "Table setup help", AutoSize = true, Margin = new Padding(6,8,3,3) };
            tableHelp.LinkClicked += delegate { OpenLink("https://github.com/xxghostkiller/mc-launcher#texture-format-tables"); };
            tableRow.Controls.Add(tableHelp);
            pickTable.Click += delegate {
                using (var dialog = new OpenFileDialog { Title = "Choose your BCPack texture format tables", Filter = "BCPack format tables|*.bin|All files|*.*" }) {
                    if (dialog.ShowDialog(this) != DialogResult.OK) return;
                    if (!FormatTables.Matches(dialog.FileName)) {
                        ShowError("The selected file does not match Dense City's texture format tables. See Table setup help."); return;
                    }
                    selectedTables = dialog.FileName; notice = ""; SaveChoices(); RefreshState();
                }
            };
            setup.Controls.Add(tableRow,0,6); setup.SetColumnSpan(tableRow,3);
            var runtime = new LinkLabel { Name = "GetMicrosoftRuntime", AutoSize = true, Margin = new Padding(3,7,3,0),
                Text = "Windows says VCRUNTIME or MSVCP is missing? Get the Microsoft runtime." };
            runtime.LinkArea = new LinkArea(runtime.Text.IndexOf("Get the", StringComparison.Ordinal), "Get the Microsoft runtime".Length);
            runtime.Links[0].LinkData = RuntimeDownload;
            runtime.LinkClicked += delegate {
                notice = "Open Microsoft's VC_redist.x64.exe, select Install or Repair, then reopen Nightshift.";
                RefreshState(); OpenLink(RuntimeDownload);
            };
            setup.Controls.Add(runtime, 0, 7); setup.SetColumnSpan(runtime, 3);
        }
        var scaleLabel = new Label { Text = "Picture quality", AutoSize = true, Font = new Font(Font, FontStyle.Bold),
            Margin = new Padding(3, 12, 3, 0) };
        main.Controls.Add(scaleLabel, 0, 4);
        var modes = new FlowLayoutPanel { AutoSize = true, WrapContents = false };
        modes.Controls.Add(forty); modes.Controls.Add(fifty); main.Controls.Add(modes, 0, 5);
        if ((string)prefs.Element("scale") == "0.5") fifty.Checked = true; else forty.Checked = true;
        tip.SetToolTip(forty, "768 × 432 input. Start here for city driving.");
        tip.SetToolTip(fifty, "960 × 540 input. A sharper image can take longer to render.");
        foreach (var button in new[] {forty, fifty}) button.CheckedChanged += delegate {
            if (button.Checked && !loading) SaveChoices();
        };
        main.Controls.Add(new Label { Text = "1080p output with PC FidelityFX · Frame generation off", AutoSize = true }, 0, 6);
        main.Controls.Add(capture, 0, 7);
        var instructions = new Label { AutoSize = true, MaximumSize = new Size(550, 0), Margin = new Padding(23,0,3,6),
            Text = "When the city is loaded, press F8 in the game and keep driving for 60 seconds." +
                (profile != null ? " Exit the game normally to save the result." : " Keep Nightshift open during the drive."),
            Visible = false };
        capture.CheckedChanged += delegate { instructions.Visible = capture.Checked; };
        main.Controls.Add(instructions, 0, 8);
        var actions = new FlowLayoutPanel { AutoSize = true, Dock = DockStyle.Fill,
            FlowDirection = FlowDirection.RightToLeft, Margin = new Padding(0, 10, 0, 0) };
        play.MinimumSize = new Size(100, 32);
        actions.Controls.Add(play); actions.Controls.Add(change);
        main.Controls.Add(actions, 0, 9); AcceptButton = play;
        var links = new FlowLayoutPanel { AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(0,8,0,0) };
        var result = new Button { Text = "Share my result…", AutoSize = true, Name = "ShareResult" };
        result.Click += delegate { Community.ShowResult(this, home, fifty.Checked ? "0.5" : "0.4"); };
        var community = new LinkLabel { Text = "See community results", AutoSize = true, Margin = new Padding(12,9,3,0) };
        community.LinkClicked += delegate { OpenLink(Community.ResultsUrl); };
        var guide = new LinkLabel { Name = "SetupGuide", AutoSize = true, Text = "Setup & downloads", UseMnemonic = false, Margin = new Padding(12,9,3,0) };
        guide.LinkClicked += delegate { OpenLink(GuideUrl); };
        var hardware = new LinkLabel { Name = "HardwareGuide", AutoSize = true, Text = "Can my PC run it?", Margin = new Padding(12,9,3,0) };
        hardware.LinkClicked += delegate { HardwareGuide.Show(this); };
        links.Controls.Add(result); links.Controls.Add(community); links.Controls.Add(guide); links.Controls.Add(hardware); main.Controls.Add(links, 0, 10);
        var credit = new Label { Text = "Built with help from AI. The traffic jams were handcrafted by traffic.",
            AutoSize = true, Margin = new Padding(3,9,3,0) };
        main.Controls.Add(credit, 0, 11);
        NightshiftLook.Style(this);
        if (!SystemInformation.HighContrast) credit.ForeColor = NightshiftLook.Muted;
        main.Controls.Add(NightshiftLook.TestRig(Font), 0, 0);
        sessionTimer.Tick += delegate { CheckSession(); };
        change.Click += delegate { editing = !editing; notice = ""; RefreshState(); };
        play.Click += delegate { StartGame(); };
        loading = false;
        RefreshState();
    }

    void OpenLink(string link)
    {
        try { using (Process.Start(new ProcessStartInfo(link) { UseShellExecute = true })) { } }
        catch (Exception ex) { ShowError("Couldn't open your browser. " + ex.Message); }
    }

    protected override void OnShown(EventArgs e)
    {
        base.OnShown(e);
        var area = Screen.FromControl(this).WorkingArea;
        if (Height > area.Height) {
            AutoSize = false;
            Controls[0].Dock = DockStyle.Top;
            AutoScroll = true;
            FormBorderStyle = FormBorderStyle.Sizable;
            Bounds = new Rectangle(area.Left + Math.Max(0, (area.Width - Width) / 2), area.Top,
                Math.Min(area.Width, Width + SystemInformation.VerticalScrollBarWidth), area.Height);
        }
    }

    void AddFileRow(int i)
    {
        var label = new Label { Text = (i + 1) + ". " + Titles[i], Font = new Font(Font, FontStyle.Bold),
            AutoSize = true, Margin = new Padding(3, 6, 3, 0) };
        setup.Controls.Add(label, 0, i * 2);
        var resource = new LinkLabel { Name = "Get" + Roles[i], AutoSize = true, Anchor = AnchorStyles.Left,
            Margin = new Padding(3,7,3,0), Text = new[] { "Get emulator ZIP", "Official game page", "Get AMD upscaler" }[i] };
        string url = i == 0 ? EmulatorDownload : i == 1 ? GamePage : ProviderDownload;
        tip.SetToolTip(resource, url);
        resource.Links[0].LinkData = url;
        resource.LinkClicked += delegate {
            notice = i == 1 ? "Rockstar lists the console editions. Setup requires your own extracted Xbox Series files on this PC." : Hints[i];
            RefreshState();
            OpenLink(url);
        };
        setup.Controls.Add(resource, 1, i * 2); setup.SetColumnSpan(resource, 2);
        var path = rows[i] = new Label { Dock = DockStyle.Fill, AutoEllipsis = true,
            MinimumSize = new Size(0, 29), TextAlign = ContentAlignment.MiddleLeft, UseMnemonic = false };
        setup.Controls.Add(path, 0, i * 2 + 1);
        var folder = folderButtons[i] = new Button { Text = "Choose folder…", AutoSize = true,
            AccessibleName = "Choose " + Titles[i] + " folder" };
        folder.Click += delegate { ChooseFolder(i); }; setup.Controls.Add(folder, 1, i * 2 + 1);
        var file = new LinkLabel { Text = "Pick file…", AutoSize = true, Anchor = AnchorStyles.Left,
            AccessibleName = "Pick " + Titles[i] + " file" };
        file.LinkClicked += delegate { ChooseFile(i, null); }; setup.Controls.Add(file, 2, i * 2 + 1);
    }

    internal void RefreshState()
    {
        int missing = -1, found = 0;
        if (profile == null) {
            for (int i = 0; i < paths.Length; i++) {
                string problem = SetupFiles.Problem(Roles[i], paths[i]);
                if (problem != null && missing < 0) missing = i;
                if (problem == null) found++;
                string missingFile = i == 0 ? "Choose the extracted Nightshift engine folder." :
                    (i == 1 ? "Use your own extracted Xbox Series game files." : "Use Pick file after the AMD download finishes.");
                rows[i].Text = problem == null ? "Ready · " + Path.GetFileName(paths[i])
                    : (String.IsNullOrEmpty(paths[i]) ? missingFile : "Needs attention · " + Path.GetFileName(paths[i]));
                tip.SetToolTip(rows[i], String.IsNullOrEmpty(paths[i]) ? Hints[i] : paths[i]);
            }
        }
        bool dense = profile == null && DensePreset.IsMatch(paths[0]);
        string table = dense ? FormatTables.Find(selectedTables, paths[0]) : null;
        tableRow.Visible = dense;
        if (dense) {
            tableLabel.Text = table == null ? "4. Texture format tables" : "4. Texture format tables · Ready";
            tip.SetToolTip(tableLabel, table ?? "Choose your local bcpack-tables.bin.");
            if (table != null) found++;
        }
        bool ready = missing < 0 && (!dense || table != null);
        bool busy = recordingPending || profileProcess != null || (recording != null && recording.GameRunning);
        title.Text = busy ? "Drive session" : (ready ? "Ready to play" : "First-time setup · " + found + " of " + (dense ? 4 : 3) + " ready");
        string next = ready ? (dense ? "Nightshift Dense City is selected." : (profile == null ? "Your game and emulator are selected." : "Your Dense Trial installation is selected."))
            : (missing < 0 ? "Select your authorized bcpack-tables.bin so Dense City can decode textures." :
               (String.IsNullOrEmpty(paths[missing]) ? Hints[missing] : SetupFiles.Problem(Roles[missing], paths[missing])));
        status.Text = String.IsNullOrEmpty(notice) ? next : (busy || ready || notice == next ? notice : notice + Environment.NewLine + next);
        setup.Visible = profile == null && (!ready || editing);
        change.Visible = profile == null && ready;
        change.Text = editing ? "Hide setup" : "Change setup…";
        play.Enabled = ready && !busy;
        bool supportsCapture = profile != null || SetupFiles.Problem(FileRole.Emulator, paths[0]) != null || SetupFiles.HasNativeFrameLog(paths[0]);
        if (!supportsCapture && capture.Checked) capture.Checked = false;
        capture.Enabled = !busy && supportsCapture;
        capture.Text = supportsCapture ? "Measure a 60-second drive with F8" : "F8 unavailable on this emulator · use Share my result to enter FPS";
        change.Enabled = !busy; setup.Enabled = !busy;
        forty.Enabled = !busy; fifty.Enabled = !busy;
        if (!SystemInformation.HighContrast) play.BackColor = play.Enabled ? NightshiftLook.Mint : NightshiftLook.Surface;
        if (!busy) ActiveControl = ready ? (Control)play : (missing < 0 ? pickTable : folderButtons[missing]);
    }

    void ChooseFolder(int i)
    {
        try {
            using (var dialog = new FolderBrowserDialog { Description = Hints[i], ShowNewFolderButton = false }) {
                if (File.Exists(paths[i])) dialog.SelectedPath = Path.GetDirectoryName(paths[i]);
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string root = dialog.SelectedPath;
                string[] matches = SetupFiles.Find(Roles[i], root);
                if (matches.Length == 0) {
                    string message = "Couldn't find the " + Titles[i].ToLowerInvariant() + " in this folder. " + Hints[i];
                    string guest = Path.Combine(root, "game_scarlett_master.exe");
                    if (i == 1 && File.Exists(guest)) message = SetupFiles.Problem(FileRole.Game, guest) ?? message;
                    message += "\n\nWould you like to pick the file directly?";
                    if (MessageBox.Show(this, message, Titles[i], MessageBoxButtons.YesNo, MessageBoxIcon.Information) == DialogResult.Yes)
                        ChooseFile(i, root);
                    return;
                }
                string chosen = matches.Length == 1 ? matches[0] : PickMatch(i, matches, root);
                if (chosen != null) SelectPath(i, chosen, root);
            }
        } catch (Exception e) { ShowError(e.Message); }
    }

    string PickMatch(int i, string[] files, string root)
    {
        using (var dialog = new Form { Text = "Choose " + Titles[i].ToLowerInvariant(), StartPosition = FormStartPosition.CenterParent,
            Font = Font, FormBorderStyle = FormBorderStyle.Sizable, MinimizeBox = false, MaximizeBox = false,
            ClientSize = new Size(480, 245) }) {
            var list = new ListBox { Dock = DockStyle.Fill, HorizontalScrollbar = true };
            string prefix = root.TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
            foreach (var file in files) list.Items.Add(file.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) ? file.Substring(prefix.Length) : file);
            var use = new Button { Text = "Use selected file", Dock = DockStyle.Bottom, Height = 34, Enabled = false, DialogResult = DialogResult.OK };
            list.SelectedIndexChanged += delegate { use.Enabled = list.SelectedIndex >= 0; };
            list.DoubleClick += delegate { if (use.Enabled) dialog.DialogResult = DialogResult.OK; };
            dialog.Controls.Add(list); dialog.Controls.Add(use); dialog.AcceptButton = use;
            return dialog.ShowDialog(this) == DialogResult.OK && list.SelectedIndex >= 0 ? files[list.SelectedIndex] : null;
        }
    }

    void ChooseFile(int i, string folder)
    {
        try {
            using (var dialog = new OpenFileDialog { Title = "Pick the " + Titles[i].ToLowerInvariant() + " file",
                Filter = i == 2 ? "FidelityFX upscaler|amd_fidelityfx_upscaler_dx12.dll|DLL files|*.dll" : "Programs (*.exe)|*.exe",
                CheckFileExists = true }) {
                if (folder != null) dialog.InitialDirectory = folder;
                else if (File.Exists(paths[i])) dialog.FileName = paths[i];
                if (dialog.ShowDialog(this) == DialogResult.OK)
                    SelectPath(i, dialog.FileName, Path.GetDirectoryName(dialog.FileName));
            }
        } catch (Exception e) { ShowError(e.Message); }
    }

    internal void SelectPath(int i, string path, string root)
    {
        string problem = SetupFiles.Problem(Roles[i], path);
        if (problem != null) { ShowError(problem); return; }
        paths[i] = path;
        notice = "";
        // Help installations that keep the runtime and its provider together.
        // Never replace a working user choice or silently choose among matches.
        for (int j = 0; j < Roles.Length; j++) {
            if (j == i || SetupFiles.Problem(Roles[j], paths[j]) == null) continue;
            var other = SetupFiles.Find(Roles[j], root);
            if (other.Length == 1) paths[j] = other[0];
        }
        SaveChoices(); RefreshState();
    }

    void SaveChoices()
    {
        try {
            Directory.CreateDirectory(home);
            prefs.SetElementValue("scale", fifty.Checked ? "0.5" : "0.4");
            if (profile == null) for (int i = 0; i < paths.Length; i++) prefs.SetElementValue(Keys[i], paths[i]);
            if (profile == null && selectedTables != null) prefs.SetElementValue("bcpackTables", selectedTables);
            var tmp = Path.Combine(home, Guid.NewGuid().ToString("N") + ".tmp");
            try {
                prefs.Save(tmp);
                if (File.Exists(prefsFile)) File.Replace(tmp, prefsFile, damaged ? prefsFile + "." + Guid.NewGuid().ToString("N") + ".bak" : null);
                else File.Move(tmp, prefsFile);
                damaged = false;
            } finally { if (File.Exists(tmp)) File.Delete(tmp); }
        } catch (Exception e) { ShowError("Your choices could not be saved for next time. " + e.Message); }
    }

    void ShowError(string message)
    {
        MessageBox.Show(this, message, "MC Nightshift", MessageBoxButtons.OK, MessageBoxIcon.Information);
    }

    void StartGame()
    {
        try {
            notice = ""; RefreshState();
            if (!play.Enabled) return;
            string scale = fifty.Checked ? "0.5" : "0.4";
            var plan = profile == null ? LaunchPlan.Portable(paths[0], paths[1], paths[2], scale, Path.Combine(home, "runtime"),selectedTables)
                : LaunchPlan.Profile(profile, scale, capture.Checked, false);
            SaveChoices();
            if (!capture.Checked) {
                using (DensePreset.Start(plan)) { }
                Close();
                return;
            }
            if (profile != null) {
                profileProcess = Process.Start(plan);
                notice = "Press F8 in the game and drive for 60 seconds. Exit normally to save your result.";
            } else {
                recordingPending = true;
                notice = "Starting the emulator. Press F8 when you reach the city.";
                recording = CityRecording.Start(plan, home, scale,
                    delegate(string message) { notice = message; RefreshState(); },
                    delegate(CityResult sample, string message) {
                        recordingPending = false; notice = message;
                        if (sample != null) notice += " Select Share my result to review it.";
                        RefreshState();
                    });
            }
            sessionTimer.Start(); RefreshState();
        } catch (Exception e) { recordingPending = false; notice = ""; RefreshState(); ShowError("Couldn't start the game. " + e.Message); }
    }

    void CheckSession()
    {
        if (profileProcess != null) {
            if (!profileProcess.HasExited) return;
            var code = profileProcess.ExitCode;
            profileProcess.Dispose(); profileProcess = null;
            notice = code == 0 ? "Session ended. Choose Share my result to review your last completed F8 drive."
                : "The emulator session ended with exit code " + code + ".";
        }
        if (recordingPending || (recording != null && recording.GameRunning)) return;
        if (recording != null) { recording.Dispose(); recording = null; }
        sessionTimer.Stop(); RefreshState();
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (recordingPending && e.CloseReason == CloseReason.UserClosing &&
            MessageBox.Show(this, "Close Nightshift and stop this recording? The game will keep running.",
                Text, MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) e.Cancel = true;
        base.OnFormClosing(e);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) {
            tip.Dispose(); sessionTimer.Dispose();
            if (recording != null) recording.Dispose();
            if (profileProcess != null) profileProcess.Dispose();
        }
        base.Dispose(disposing);
    }

    [STAThread]
    static void Main()
    {
        Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
        string home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "MC Launcher");
        try { Application.Run(new Launcher(home)); }
        catch (Exception e) { MessageBox.Show(e.Message, "MC Nightshift", MessageBoxButtons.OK, MessageBoxIcon.Error); }
    }
}

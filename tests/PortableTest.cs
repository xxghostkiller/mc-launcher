// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;

internal static class PortableTest
{
    static void Check(bool ok, string message) { if (!ok) throw new Exception(message); }

    [STAThread]
    public static void Main(string[] args)
    {
        string root = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "nightshift-test-" + Guid.NewGuid().ToString("N"))).FullName;
        string knownTable = Environment.GetEnvironmentVariable(FormatTables.Variable);
        try {
            string bad = Path.Combine(root, "wrong.bin");
            File.WriteAllBytes(bad, new byte[77982]);
            Check(!FormatTables.Matches(bad), "Invalid format data passed the digest check.");
            string generic = Path.Combine(root, "standalone-test.exe");
            File.Copy(Application.ExecutablePath, generic);
            var plan = LaunchPlan.Portable(generic, bad, bad, "0.4", Path.Combine(root, "generic"));
            Check(plan.EnvironmentVariables["VICTORY_FRAMEGEN"] == "0" &&
                  plan.WorkingDirectory == Path.Combine(root, "generic"), "Generic engine behavior changed.");
            Check(!DensePreset.IsMatch(generic), "Unrelated engine identified as Dense City.");
            if (args.Length != 0) {
                string engine = Path.Combine(root, "victory-maximum-dense.exe");
                File.Copy(args[0], engine);
                Check(DensePreset.IsMatch(engine), "Local build and selected engine do not match.");
                Check(SetupFiles.Problem(FileRole.Emulator,engine) == null && SetupFiles.HasNativeFrameLog(engine),
                      "Released engine was rejected by first-time setup or lost native F8.");
                Environment.SetEnvironmentVariable(FormatTables.Variable, null);
                bool blocked = false;
                try { LaunchPlan.Portable(engine, bad, bad, "0.4", root, bad); }
                catch (InvalidDataException) { blocked = true; }
                Check(blocked, "Play should require valid texture tables.");
                if (FormatTables.Matches(knownTable)) {
                    foreach (string scale in new[] {"0.4", "0.5"}) {
                        plan = LaunchPlan.Portable(engine, bad, bad, scale, root, knownTable);
                        Check(plan.EnvironmentVariables[FormatTables.Variable] == Path.GetFullPath(knownTable) &&
                              plan.EnvironmentVariables["VICTORY_RENDER_SCALE"] == scale &&
                              plan.EnvironmentVariables["VICTORY_FRAMEGEN"] == "0" &&
                              plan.EnvironmentVariables["VICTORY_FSR_FRAMEGEN"] == "0" &&
                              plan.EnvironmentVariables["VICTORY_MAX_V5_PSO_HISTORY"] == "1" &&
                              plan.EnvironmentVariables["VICTORY_MAX_V4_VECTOR_UPLOADS"] == "1" &&
                              plan.WorkingDirectory == Path.Combine(root, "DenseCity"), "Wrong city plan.");
                    }
                    Console.WriteLine("PASS both city scales, native rendering, supplied local format tables and isolated player state.");
                }
                using (var form = new Launcher(Path.Combine(root, "settings"))) {
                    form.ShowInTaskbar = false; form.Opacity = 0; form.Show();
                    form.SelectPath(0, engine, root);
                    Check(form.Controls.Find("TablesRow",true)[0].Visible &&
                          !form.Controls.Find("PlayButton",true)[0].Enabled, "Setup missed the required player file.");
                    form.Close();
                }
                using (var help = Process.Start(new ProcessStartInfo(engine, "--help") {
                    UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true })) {
                    string usage = help.StandardOutput.ReadToEnd(); help.WaitForExit();
                    Check(help.ExitCode == 0 && usage.Contains("run"), "Public CLI entry point failed.");
                }
            }
            Console.WriteLine("PASS launcher selection, external format validation and portable launch checks.");
        } finally {
            Environment.SetEnvironmentVariable(FormatTables.Variable, knownTable);
            Directory.Delete(root, true);
        }
    }
}

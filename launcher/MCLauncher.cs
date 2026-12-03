// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("MC Nightshift")]
[assembly: AssemblyProduct("MC Nightshift")]
[assembly: AssemblyCopyright("Copyright © 2026 xxghostkiller. GPL-3.0-or-later.")]
[assembly: AssemblyVersion("1.3.0.0")]
[assembly: AssemblyFileVersion("1.3.0.0")]

internal static class LaunchPlan
{
    static string Scale(string value)
    {
        if (value != "0.4" && value != "0.5") throw new ArgumentException("Select 40% or 50%.");
        return value;
    }

    static string FilePath(string name, string value)
    {
        if (String.IsNullOrWhiteSpace(value) || !File.Exists(value))
            throw new FileNotFoundException("Choose an existing " + name + ".");
        return Path.GetFullPath(value);
    }

    // Both arguments quoted here are existing Windows file names. Neither can
    // contain a double quote or end in a backslash. The child runs without cmd.
    static string Quote(string path) { return "\"" + path + "\""; }

    public static ProcessStartInfo Profile(string script, string scale, bool measure, bool check)
    {
        script = FilePath("Dense Trial script", script);
        var psi = new ProcessStartInfo {
            FileName = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"),
            Arguments = "-NoProfile -ExecutionPolicy Bypass -File " + Quote(script) + " -Scale " + Scale(scale)
                + (measure ? " -Measure" : "") + (check ? " -Check" : ""),
            UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(script)
        };
        psi.EnvironmentVariables.Remove("PSModulePath");
        return psi;
    }

    public static ProcessStartInfo Portable(string emulator, string game, string provider, string scale, string state, string tables = null)
    {
        scale = Scale(scale);
        emulator = FilePath("VIctory emulator executable", emulator);
        game = FilePath("game executable", game);
        provider = FilePath("FidelityFX provider DLL", provider);
        if (String.Equals(emulator, game, StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Choose the emulator and the guest game executable separately.");
        if (String.Equals(emulator, Application.ExecutablePath, StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Choose your emulator executable in the emulator field.");
        state = Path.GetFullPath(state);
        var psi = new ProcessStartInfo {
            FileName = emulator, Arguments = "run " + Quote(game) + " --console series-s --execute",
            UseShellExecute = false, WorkingDirectory = state
        };
        var env = psi.EnvironmentVariables;
        if (DensePreset.ApplyIfMatched(psi)) {
            string verified = FormatTables.Find(tables, emulator);
            if (verified == null) throw new InvalidDataException("Select your authorized bcpack-tables.bin before starting Dense City.");
            env[FormatTables.Variable] = verified;
            state = Path.Combine(state, "DenseCity");
            psi.WorkingDirectory = state;
        }
        env["VICTORY_GAME_DIR"] = Path.GetDirectoryName(game);
        env["VICTORY_DATA_DIR"] = Path.Combine(state, "data");
        env["VICTORY_CACHE_DIR"] = Path.Combine(state, "cache");
        env["VICTORY_RENDER_SCALE"] = scale;
        env["VICTORY_FSR_PATH"] = "1";
        env["VICTORY_FSR_DLL"] = provider;
        env["VICTORY_DLSS"] = "0";
        env["VICTORY_FRAMEGEN"] = "0";
        env["VICTORY_FSR_FRAMEGEN"] = "0";
        env.Remove("VICTORY_OFG_X");
        env.Remove("VICTORY_OWN_UPSCALER");
        env["VICTORY_SETTINGS_MENU"] = "0";
        env["VICTORY_RENDER_1080P"] = "0";
        env["VICTORY_NATIVE_1440P"] = "0";
        var config = Path.Combine(Path.GetDirectoryName(emulator), "victory.toml");
        if (String.IsNullOrEmpty(env["VICTORY_CONFIG"]) && File.Exists(config)) env["VICTORY_CONFIG"] = config;
        Directory.CreateDirectory(env["VICTORY_DATA_DIR"]);
        Directory.CreateDirectory(env["VICTORY_CACHE_DIR"]);
        return psi;
    }
}

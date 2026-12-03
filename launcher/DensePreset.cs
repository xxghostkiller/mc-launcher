// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Xml;

// The Dense Trial's normal-play profile. F8 measures native presents without
// enabling the historical benchmark's additional GPU sampling or trace passes.
internal static class DensePreset
{
    private static readonly ConditionalWeakTable<ProcessStartInfo, object> DensePlans =
        new ConditionalWeakTable<ProcessStartInfo, object>();
    private static readonly object CacheLock = new object();
    private static string cachedPath;
    private static long cachedLength, cachedWrite;
    private static bool cachedMatch;

    private static bool Matches(Stream stream)
    {
        using (SHA256 sha = SHA256.Create())
            return String.Equals(BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", ""),
                DenseBuildId.Sha256, StringComparison.OrdinalIgnoreCase);
    }

    internal static bool IsMatch(string path)
    {
        if (String.IsNullOrWhiteSpace(path)) return false;
        try {
            var file = new FileInfo(path);
            if (!file.Exists) return false;
            lock (CacheLock) {
                long length = file.Length, write = file.LastWriteTimeUtc.Ticks;
                if (String.Equals(file.FullName, cachedPath, StringComparison.OrdinalIgnoreCase)
                    && length == cachedLength && write == cachedWrite) return cachedMatch;
                bool match;
                using (FileStream stream = File.OpenRead(file.FullName)) match = Matches(stream);
                cachedPath = file.FullName; cachedLength = length; cachedWrite = write; cachedMatch = match;
                return match;
            }
        } catch (IOException) { return false; }
          catch (UnauthorizedAccessException) { return false; }
          catch (ArgumentException) { return false; }
          catch (NotSupportedException) { return false; }
    }

    // Call before assigning the player's paths, scale, frame-generation
    // settings and optional native frame logger to the child's environment.
    internal static bool ApplyIfMatched(ProcessStartInfo plan)
    {
        if (!IsMatch(plan.FileName)) return false;
        var env = plan.EnvironmentVariables;
        foreach (string name in env.Keys.Cast<string>().ToArray()) {
            if (name.StartsWith("VICTORY_", StringComparison.OrdinalIgnoreCase)
                && !name.Equals("VICTORY_BCPACK_TABLES", StringComparison.OrdinalIgnoreCase)) env.Remove(name);
        }
        Action<string, string> set = (value, names) => {
            foreach (string name in names.Split(' ')) env["VICTORY_" + name] = value;
        };
        set("1", "AMBIENT_SPECULAR ASK_FIRST CARD_AWAKE CARD_REHASH_RUNS EARLY_DEPTH FAULT_UNLOCKED " +
            "HEAP_SYNC_AT_SUBMIT HEAP_SYNC_FIRST HELPER_PRIORITY INDIRECT_WINDOW JOIN_COPIES LAUNCHER_KEYS " +
            "MAP_THREADS OFF_LINE PASSES_HOT PIPELINE_BOOK PRELUDE_UPLOADS RELAY_COPY SHOW_AFTER SHOW_NEW_LATER " +
            "SPANS_QUICK STORE_BESIDE SUBMIT_SPLIT SYNC_FINE SYNC_IN_PLACE TABLED_REREAD TEXTURE_NO_WAIT " +
            "TEXTURE_POOL THIN UPLOAD_AHEAD WC_NO_BACK WIDE_BACK V4_CHECK_RECORDING V4_TARGETED_PSO_WAIT " +
            "V4_MESHLET_FOLD MAX_RELOCATION MAX_V2_UPLOAD_RANGES MAX_V2_SLOT_BATCH V2_RELOCATION_AUDIT " +
            "V2_GRAPHICS_STATES V2_PSO_EVENTS MAX_V3_DIRECT_TEXTURE_COPY MAX_V4_STRUCTURED_MOVE_LIST " +
            "MAX_V4_VECTOR_UPLOADS MAX_V5_PSO_HISTORY");
        set("0", "LEVELS_ON_DEMAND POOL_SMALL QUEUE_HOST_TEXTURES RIPE_BLOCKS TEXTURE_CATCHUP " +
            "MAX_GPU_GATHER CARD_SPANS MAX_V4_GPU_SAMPLE MAX_V4_MEMORY_TELEMETRY MAX_V4_COMPUTE_PREWARM " +
            "MAX_V4_PSO_EVENTS MAX_V5_PARTIAL_RELOCATION MAX_V5_TRANSFER_DETAIL");
        set("0.8", "AMBIENT"); set("1.5", "AMBIENT_AIR");
        set("2", "CARD_STEPS INDIRECT_BATCH RELAY"); set("8", "JOIN_PARTS TEXSPK_PASS_MS");
        set("16", "TEXTURE_STAGE_MS"); set("50", "GUARD_HOT"); set("64", "CARD_BUFFERS_MIN_KB");
        set("1024", "WC_NO_BACK_MIN_KB"); set("6144", "VRAM_BUDGET_MB");
        set("fullscreen", "DISPLAY"); set("copies", "SOFT_VIEWS"); set("performance", "DLSS_MODE");
        set("series-s", "CONSOLE");
        DensePlans.GetValue(plan, p => new object());
        return true;
    }

    // These values are from the graphics settings used by the recorded city trial.
    private static readonly Dictionary<string, string> CityGraphics = new Dictionary<string, string> {
        {"lodScale", "0.600000"}, {"grassLod", "0.400000"},
        {"shadowParticleShadows","false"}, {"rtDynamicShadows","false"},
        {"waterReflectionResX","256"}, {"waterReflectionResY","128"}, {"waterReflectionSSR","false"},
        {"maxTexUpgradesPerFrame","5"}, {"motionBlur","true"}, {"rtLODLightShadows","false"},
        {"shadowAlphaTintedShadows","false"}, {"shadowLongShadows","false"},
        {"directionalScreenSpaceShadowQuality","0.000000"}, {"worldHeightShadowQuality","0.000000"}
    };

    private static XmlDocument ReadSettings(string text)
    {
        var doc = new XmlDocument { XmlResolver = null };
        var options = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit,
            XmlResolver = null, MaxCharactersInDocument = 1048576 };
        using (XmlReader reader = XmlReader.Create(new StringReader(text), options)) doc.Load(reader);
        return doc;
    }

    // Only recognized attributes inside the unique advanced graphics section
    // may change. The player's own XML supplies the whole document.
    internal static string CityGraphicsText(string text)
    {
        XmlDocument old = ReadSettings(text);
        const string sectionPath = "/rage__fwSystemSettingsCollection/advancedGraphics";
        if (old.SelectNodes(sectionPath).Count != 1) return null;
        MatchCollection sections = Regex.Matches(text, @"(?s)<advancedGraphics>.*?</advancedGraphics>");
        if (sections.Count != 1) return null;
        Match section = sections[0];
        string body = section.Value;
        foreach (var kv in CityGraphics) {
            XmlNodeList values = old.SelectNodes(sectionPath + "/" + kv.Key + "/@value");
            if (values.Count != 1) return null;
            if (values[0].Value == kv.Value) continue;
            string pattern = "(?<prefix><" + kv.Key + "\\s+value=\")" +
                Regex.Escape(values[0].Value) + "(?=\"\\s*/>)";
            if (Regex.Matches(body, pattern).Count != 1) return null;
            body = Regex.Replace(body, pattern, m => m.Groups["prefix"].Value + kv.Value);
        }
        if (body == section.Value) return text;
        string updated = text.Substring(0, section.Index) + body + text.Substring(section.Index + section.Length);
        XmlDocument check = ReadSettings(updated);
        foreach (var kv in CityGraphics) {
            XmlNodeList values = check.SelectNodes(sectionPath + "/" + kv.Key + "/@value");
            if (values.Count != 1 || values[0].Value != kv.Value) return null;
        }
        return updated;
    }

    private static void RequirePlainPath(string path)
    {
        for (string p = Path.GetFullPath(path); p != null; p = Path.GetDirectoryName(p))
            if ((File.GetAttributes(p) & FileAttributes.ReparsePoint) != 0)
                throw new IOException("The private city profile contains a linked path.");
    }

    private static void ApplyCityGraphicsOnce(string state)
    {
        string file = Path.Combine(state, @"data\7952987A\storage\settings\settings.xml");
        string applied = Path.Combine(state, ".nightshift-city-graphics-v1");
        string backup = file + ".before-nightshift";
        if (!File.Exists(file) || File.Exists(applied) || File.Exists(backup)) return;
        RequirePlainPath(file);
        var encoding = new UTF8Encoding(false, true);
        using (FileStream input = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete)) {
            if (input.Length == 0 || input.Length > 1048576) return;
            byte[] bytes;
            using (var reader = new BinaryReader(input, Encoding.UTF8, true)) bytes = reader.ReadBytes((int)input.Length);
            int start = bytes.Length >= 3 && bytes[0] == 239 && bytes[1] == 187 && bytes[2] == 191 ? 3 : 0;
            string original = encoding.GetString(bytes, start, bytes.Length - start);
            string updated = CityGraphicsText(original);
            if (updated == null) return;
            if (updated != original) {
                string tmp = file + "." + Guid.NewGuid().ToString("N") + ".tmp";
                try {
                    using (var output = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                        output.Write(bytes, 0, start);
                        byte[] encoded = encoding.GetBytes(updated);
                        output.Write(encoded, 0, encoded.Length); output.Flush(true);
                    }
                    File.Replace(tmp, file, backup);
                } finally { if (File.Exists(tmp)) File.Delete(tmp); }
            }
        }
        // The player can edit the values later, or restore the original backup.
        using (File.Open(applied, FileMode.CreateNew, FileAccess.Write, FileShare.None)) { }
    }

    private static bool LastSessionActive(string file)
    {
        if (!File.Exists(file)) return false;
        RequirePlainPath(file);
        string[] lines = File.ReadAllLines(file);
        int pid; long ticks;
        if (lines.Length == 2 && Int32.TryParse(lines[0], out pid) && Int64.TryParse(lines[1], out ticks)) {
            try {
                using (Process process = Process.GetProcessById(pid))
                    return process.StartTime.ToUniversalTime().Ticks == ticks && !process.HasExited;
            } catch (ArgumentException) { return false; }
              catch (InvalidOperationException) { return false; }
        }
        // A crash between CreateProcess and recording its PID leaves only
        // this marker. Conservatively check the last executable's name.
        if (lines.Length != 2 || lines[0] != "starting") throw new IOException("The private city session marker is unreadable.");
        Process[] candidates = Process.GetProcessesByName(lines[1]);
        try { return candidates.Length > 0; } finally { foreach (var p in candidates) p.Dispose(); }
    }

    private static void SessionMarker(string file, string first, string second)
    {
        string tmp = file + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try {
            File.WriteAllLines(tmp, new[] {first, second});
            if (File.Exists(file)) File.Replace(tmp, file, null); else File.Move(tmp, file);
        } finally { if (File.Exists(tmp)) File.Delete(tmp); }
    }

    internal static Process Start(ProcessStartInfo plan)
    {
        object marker;
        if (!DensePlans.TryGetValue(plan, out marker)) return Process.Start(plan);
        string state = Path.GetFullPath(plan.WorkingDirectory);
        if (!String.Equals(Path.Combine(state, "data"), plan.EnvironmentVariables["VICTORY_DATA_DIR"],
            StringComparison.OrdinalIgnoreCase) || !String.Equals(Path.GetFileName(state), "DenseCity",
            StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("The city launch needs its own DenseCity data directory.");
        RequirePlainPath(state);
        string guard = Path.Combine(state, ".nightshift-start.lock");
        if (File.Exists(guard)) RequirePlainPath(guard);
        using (FileStream exe = File.OpenRead(plan.FileName))
        using (File.Open(guard, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None)) {
            if (!Matches(exe)) throw new IOException("The selected engine changed. Select the city engine again.");
            string active = Path.Combine(state, ".nightshift-session");
            if (LastSessionActive(active)) throw new IOException("The city engine is already using this player profile. Close it before starting again.");
            try { ApplyCityGraphicsOnce(state); }
            catch (IOException) { /* Shared, unusual or incomplete settings can keep their original values. */ }
            catch (UnauthorizedAccessException) { }
            catch (XmlException) { }
            catch (DecoderFallbackException) { }
            SessionMarker(active, "starting", Path.GetFileNameWithoutExtension(plan.FileName));
            Process game;
            try { game = Process.Start(plan); }
            catch { File.Delete(active); throw; }
            try {
                SessionMarker(active, game.Id.ToString(CultureInfo.InvariantCulture),
                    game.StartTime.ToUniversalTime().Ticks.ToString(CultureInfo.InvariantCulture));
            } catch (InvalidOperationException) { }
              catch (Win32Exception) { }
              catch (IOException) { }
              catch (UnauthorizedAccessException) { }
            return game;
        }
    }
}

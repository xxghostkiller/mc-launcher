// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;

internal enum FileRole { Emulator, Game, Provider }

// Discovery stays inside the chosen folder and these known locations. Read PE
// headers as data; never load a candidate DLL or run a candidate executable.
internal static class SetupFiles
{
    const string Guest = "game_scarlett_master.exe";
    const string Provider = "amd_fidelityfx_upscaler_dx12.dll";
    static readonly string[] RuntimeFolders = { "", "Runtime", "bin", @"bin\x64", "x64", @"Runtime\x64", "fsr", @"Kits\FidelityFX\signedbin" };
    static readonly string[] GameFolders = { "", "Game", "Content" };
    static readonly string[] Tools = { "launcher", "updater", "setup", "installer", "uninstall", "probe", "diagnostic" };
    static readonly StringComparer Names = StringComparer.OrdinalIgnoreCase;

    static bool AccessibleFolder(string root, string relative)
    {
        var current = root;
        if ((File.GetAttributes(current) & FileAttributes.ReparsePoint) != 0) return false;
        foreach (var part in relative.Split(new[] { '\\' }, StringSplitOptions.RemoveEmptyEntries)) {
            current = Path.Combine(current, part);
            if (!Directory.Exists(current) || (File.GetAttributes(current) & FileAttributes.ReparsePoint) != 0) return false;
        }
        return true;
    }

    public static string[] Find(FileRole role, string root)
    {
        if (String.IsNullOrWhiteSpace(root) || !Directory.Exists(root)) return new string[0];
        root = Path.GetFullPath(root);
        if (Names.Equals(root.TrimEnd('\\', '/'), Path.GetPathRoot(root).TrimEnd('\\', '/'))) return new string[0];
        var files = new HashSet<string>(Names);
        foreach (var relative in role == FileRole.Game ? GameFolders : RuntimeFolders) {
            try {
                if (!AccessibleFolder(root, relative)) continue;
                var dir = Path.Combine(root, relative);
                IEnumerable<string> entries = role == FileRole.Emulator
                    ? Directory.EnumerateFiles(dir, "*.exe", SearchOption.TopDirectoryOnly)
                    : new[] { Path.Combine(dir, role == FileRole.Game ? Guest : Provider) };
                foreach (var path in entries) {
                    if (!File.Exists(path) || (File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) continue;
                    var name = Path.GetFileName(path);
                    if (role == FileRole.Emulator && !EngineName(name)) continue;
                    if (Problem(role, path) == null) files.Add(Path.GetFullPath(path));
                }
            } catch (UnauthorizedAccessException) { /* another allowed subfolder can still match */ }
              catch (IOException) { /* unavailable or moved during discovery */ }
        }
        return files.OrderBy(s => s, Names).ToArray();
    }

    static bool EngineName(string filename)
    {
        var name = Path.GetFileNameWithoutExtension(filename).ToLowerInvariant();
        return (name == "victory" || name == "victoryunified" || name == "foxhound"
            || name.StartsWith("victory-", StringComparison.Ordinal) || name.StartsWith("victoryunified-", StringComparison.Ordinal))
            && !Tools.Any(name.Contains);
    }

    sealed class Section
    {
        public string Name;
        public uint Address, Size, Offset;
    }

    static long Offset(List<Section> sections, uint rva)
    {
        foreach (var s in sections)
            if (rva >= s.Address && rva - s.Address < s.Size) return (long)s.Offset + (rva - s.Address);
        return -1;
    }

    static bool HasXboxImport(BinaryReader reader, List<Section> sections, uint imports)
    {
        long first = Offset(sections, imports);
        if (imports == 0 || first < 0) return false;
        for (int i = 0; i < 1024; ++i) {
            if (first + i * 20 + 20 > reader.BaseStream.Length) break;
            reader.BaseStream.Position = first + i * 20 + 12;
            uint rva = reader.ReadUInt32();
            if (rva == 0) break;
            long offset = Offset(sections, rva);
            if (offset < 0) continue;
            reader.BaseStream.Position = offset;
            string name = Encoding.ASCII.GetString(reader.ReadBytes(160)).Split('\0')[0].ToLowerInvariant();
            if (name.Contains("scarlett") || name.Contains("xbox") || name == "d3d12_xs.dll" || name == "xg_xs.dll") return true;
        }
        return false;
    }

    static bool HasProviderExports(BinaryReader reader, List<Section> sections, uint exports)
    {
        long directory = Offset(sections, exports);
        if (exports == 0 || directory < 0 || directory + 40 > reader.BaseStream.Length) return false;
        reader.BaseStream.Position = directory + 24;
        uint count = reader.ReadUInt32();
        reader.BaseStream.Position += 4;
        long names = Offset(sections, reader.ReadUInt32());
        if (names < 0 || count > 65536 || names + 4L * count > reader.BaseStream.Length) return false;
        var needed = new HashSet<string>(new[] { "ffxCreateContext", "ffxDestroyContext", "ffxConfigure", "ffxDispatch", "ffxQuery" });
        for (uint i = 0; i < count && needed.Count > 0; i++) {
            reader.BaseStream.Position = names + 4L * i;
            long symbol = Offset(sections, reader.ReadUInt32());
            if (symbol < 0) continue;
            reader.BaseStream.Position = symbol;
            needed.Remove(Encoding.ASCII.GetString(reader.ReadBytes(40)).Split('\0')[0]);
        }
        return needed.Count == 0;
    }

    sealed class Fingerprint
    {
        public long Length, Ticks;
        public bool Engine, NativeFrames;
    }
    static readonly Dictionary<string, Fingerprint> EngineCache = new Dictionary<string, Fingerprint>(Names);

    // A validated engine has already been read by Problem during setup.
    public static bool HasNativeFrameLog(string path)
    {
        Fingerprint info;
        return EngineCache.TryGetValue(Path.GetFullPath(path), out info) && info.Engine && info.NativeFrames;
    }

    // Only the selected engine (or plausibly named candidates in a chosen
    // emulator directory) is scanned. Large game executables need only their
    // short image header and import directory. Cache results during setup.
    static bool IsEngine(string path, BinaryReader reader, List<Section> sections)
    {
        long len = reader.BaseStream.Length, ticks = File.GetLastWriteTimeUtc(path).Ticks;
        Fingerprint cached;
        if (EngineCache.TryGetValue(path, out cached) && cached.Length == len && cached.Ticks == ticks) return cached.Engine;
        var markers = new[] { "VICTORY_RENDER_SCALE", "VICTORY_FSR_DLL", "VICTORY_FSR_PATH", "Run an Xbox Series title natively on Windows", "VICTORY_NATIVE_FRAME_TIMES" };
        var wide = markers.Select(s => Encoding.ASCII.GetString(Encoding.Unicode.GetBytes(s))).ToArray();
        var found = new bool[markers.Length];
        var bytes = new byte[65536 + 96];
        bool ok = false;
        foreach (var s in sections.Where(s => s.Name == ".rdata" || s.Name == ".data" || s.Name == ".text")
            .OrderBy(s => s.Name == ".rdata" ? 0 : s.Name == ".data" ? 1 : 2)) {
            reader.BaseStream.Position = s.Offset;
            int carry = 0;
            long remaining = Math.Min(s.Size, 32L << 20);
            while (remaining > 0) {
                int count = reader.BaseStream.Read(bytes, carry, (int)Math.Min(65536, remaining));
                if (count == 0) break;
                int total = count + carry;
                string chunk = Encoding.ASCII.GetString(bytes, 0, total);
                for (int i = 0; i < found.Length; i++)
                    found[i] |= chunk.IndexOf(markers[i], StringComparison.Ordinal) >= 0 || chunk.IndexOf(wide[i], StringComparison.Ordinal) >= 0;
                ok = found[0] && found[1] && (found[2] || found[3]);
                carry = Math.Min(96, total);
                Buffer.BlockCopy(bytes, total - carry, bytes, 0, carry);
                remaining -= count;
                if (ok && found[4]) break;
            }
            if (ok && found[4]) break;
        }
        if (EngineCache.Count >= 64) EngineCache.Clear();
        EngineCache[path] = new Fingerprint { Length = len, Ticks = ticks, Engine = ok, NativeFrames = found[4] };
        return ok;
    }

    public static string Problem(FileRole role, string path)
    {
        string what = role == FileRole.Emulator ? "emulator" : role == FileRole.Game ? "game" : "FidelityFX provider";
        if (String.IsNullOrWhiteSpace(path) || !File.Exists(path)) return "Choose the " + what + " from your installation.";
        try {
            path = Path.GetFullPath(path);
            string name = Path.GetFileName(path);
            bool dll = role == FileRole.Provider;
            if (dll && !Names.Equals(name, Provider)) return "Choose " + Provider + " from your FidelityFX installation.";
            if (!dll && !Names.Equals(Path.GetExtension(path), ".exe")) return "Choose the " + what + " executable (.exe).";
            if (role == FileRole.Emulator && Names.Equals(name, Guest)) return "This is the game. Choose the VIctoryUnified emulator executable instead.";
            var product = dll ? null : FileVersionInfo.GetVersionInfo(path).ProductName;
            if (!dll && (Names.Equals(product, "MC Launcher") || Names.Equals(product, "MC Nightshift")
                || Names.Equals(name, "MC Launcher.exe") || Names.Equals(name, "MC-Launcher.exe")
                || Names.Equals(name, "MC Nightshift.exe") || Names.Equals(name, "MC-Nightshift.exe")))
                return "This is the launcher. Choose the " + what + " from your installation.";
            string invalid = "Choose a complete 64-bit " + what + (dll ? " DLL." : " executable.");
            using (var f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            using (var r = new BinaryReader(f)) {
                if (f.Length < 64 || r.ReadUInt16() != 0x5A4D) return invalid;
                f.Position = 60;
                int pe = r.ReadInt32();
                if (pe < 64 || pe > f.Length - 24) return invalid;
                f.Position = pe;
                if (r.ReadUInt32() != 0x4550 || r.ReadUInt16() != 0x8664) return invalid;
                int num = r.ReadUInt16();
                f.Position = pe + 20L;
                int opt = r.ReadUInt16(), flags = r.ReadUInt16();
                if (opt < 112 || num < 1 || num > 96 || f.Position + opt + num * 40L > f.Length
                    || (flags & 2) == 0 || ((flags & 0x2000) != 0) != dll || r.ReadUInt16() != 0x20B) return invalid;
                f.Position = pe + 24L + 68;
                int subsystem = r.ReadUInt16();
                if (role == FileRole.Emulator && subsystem == 2 && Names.Equals(name, "VIctoryUnified.exe"))
                    return "This is VIctoryUnified’s launcher. Pick victory.exe in the same extracted folder.";
                uint imports = 0, exports = 0;
                if (opt >= 128) {
                    f.Position = pe + 24L + 108;
                    uint directories = r.ReadUInt32();
                    if (directories > 0) exports = r.ReadUInt32();
                    if (directories >= 2) { f.Position += 4; imports = r.ReadUInt32(); }
                }
                var sections = new List<Section>();
                for (int i = 0; i < num; i++) {
                    f.Position = pe + 24L + opt + 40 * i;
                    var s = new Section { Name = Encoding.ASCII.GetString(r.ReadBytes(8)).TrimEnd('\0') };
                    f.Position += 4; s.Address = r.ReadUInt32(); s.Size = r.ReadUInt32(); s.Offset = r.ReadUInt32();
                    if ((long)s.Offset + s.Size > f.Length) return invalid;
                    sections.Add(s);
                }
                if (dll) return HasProviderExports(r, sections, exports) ? null
                    : "This DLL is missing the PC FidelityFX upscaler functions. Choose the DirectX 12 upscaler DLL from your installation.";
                bool xbox = subsystem == 14 || sections.Any(s => s.Name == ".xbld") || HasXboxImport(r, sections, imports);
                if (role == FileRole.Game) {
                    if (EngineName(name)) return "This looks like the emulator. Choose the executable in your game folder.";
                    if (Names.Equals(name, Guest)) {
                        var pack = new FileInfo(Path.Combine(Path.GetDirectoryName(path), "shaders.rpf"));
                        if (!pack.Exists || pack.Length == 0)
                            return "The game executable is here, but shaders.rpf is missing or empty. Choose the complete extracted game folder.";
                        return null;
                    }
                    if (xbox) return null;
                    return "Choose the Xbox Series game executable from your extracted game folder.";
                }
                if (!xbox && IsEngine(path, r, sections)) return null;
                return "Choose the VIctoryUnified command-line emulator executable that supports render scale.";
            }
        } catch (UnauthorizedAccessException) { return "Windows could not read the selected " + what + ". Choose an accessible file."; }
          catch (IOException) { return "Windows could not read the selected " + what + ". Choose the file again."; }
          catch (ArgumentException) { return "Choose a valid " + what + " file."; }
          catch (System.ComponentModel.Win32Exception) { return "Choose a readable " + what + " file."; }
    }
}

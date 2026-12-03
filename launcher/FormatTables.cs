// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Security.Cryptography;

internal static class FormatTables
{
    internal const string FileName = "bcpack-tables.bin";
    internal const string Variable = "VICTORY_BCPACK_TABLES";
    const string Digest = "1f1d4760419202bb5672f0c428ce51e456b5d08fbaec8f371d043fd94e01c36b";

    internal static bool Matches(string path)
    {
        if (String.IsNullOrWhiteSpace(path) || !File.Exists(path)) return false;
        try {
            using (var file = File.OpenRead(path))
            using (var sha = SHA256.Create())
                return file.Length == 77982 && String.Equals(
                    BitConverter.ToString(sha.ComputeHash(file)).Replace("-", ""), Digest, StringComparison.OrdinalIgnoreCase);
        } catch (IOException) { return false; }
          catch (UnauthorizedAccessException) { return false; }
    }

    internal static string Find(string selected, string engine)
    {
        var folder = Path.GetDirectoryName(engine);
        foreach (string path in new[] { selected, Environment.GetEnvironmentVariable(Variable),
                 Path.Combine(folder, FileName) }) {
            if (Matches(path)) return Path.GetFullPath(path);
        }
        return null;
    }
}

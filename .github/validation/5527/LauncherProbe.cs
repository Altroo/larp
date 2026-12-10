using System;
using System.Collections.Generic;
using System.IO;

internal static class LauncherProbe
{
    public static void Main(string[] args)
    {
        var lines = new List<string>(args);
        lines.Add(Directory.GetCurrentDirectory());
        lines.Add(Environment.GetEnvironmentVariable("LARP_FRAME_RATE"));
        lines.Add(Environment.GetEnvironmentVariable("LARP_CACHE_DIR"));
        lines.Add(Environment.GetEnvironmentVariable("LARP_DATA_DIR"));
        lines.Add(Environment.GetEnvironmentVariable("PROBE_OVERRIDE"));
        File.WriteAllLines(Environment.GetEnvironmentVariable("PROBE_RESULT"), lines);
        Console.WriteLine("stdout marker");
        Console.Error.WriteLine("stderr marker");
    }
}

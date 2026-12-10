using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Threading;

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
        string liveLog = Environment.GetEnvironmentVariable("PROBE_LIVE_LOG");
        if (!String.IsNullOrEmpty(liveLog))
        {
            for (int attempt = 0; attempt < 50 && new FileInfo(liveLog).Length == 0; attempt++)
                Thread.Sleep(100);
            if (new FileInfo(liveLog).Length == 0) Environment.Exit(91);
            byte[] bytes = Encoding.UTF8.GetBytes(new string('\u6c34', 65536) + "\r\n");
            Console.OpenStandardError().Write(bytes, 0, bytes.Length);
            Console.OpenStandardOutput().Write(bytes, 0, bytes.Length);
            Environment.ExitCode = 23;
        }
    }
}

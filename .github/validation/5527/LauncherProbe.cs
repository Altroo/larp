using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;

internal static class LauncherProbe
{
    public static void Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--restart-probe")
        {
            Thread.Sleep(200);
            Console.Error.WriteLine("replacement output");
            return;
        }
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
            Process.Start(new ProcessStartInfo(Environment.GetCommandLineArgs()[0], "--restart-probe")
                          { UseShellExecute = false }).Dispose();
            Environment.ExitCode = 23;
        }
        string lockedLog = Environment.GetEnvironmentVariable("PROBE_LOCK_LOG");
        if (!String.IsNullOrEmpty(lockedLog))
        {
            using (var locked = new FileStream(lockedLog, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
            {
                locked.Lock(1024, 4 * 1024 * 1024);
                byte[] block = new byte[65536];
                try
                {
                    for (int i = 0; i < 256; i++)
                        Console.OpenStandardOutput().Write(block, 0, block.Length);
                }
                catch (IOException) { }
            }
        }
    }
}

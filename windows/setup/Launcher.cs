using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;

/// The short command `hubclip`. A batch file would not do: cmd runs what
/// follows an & in a text as a command of its own.
static class Launcher
{
    static int Main()
    {
        var folder = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var command = Path.Combine(folder, @"Programs\HubClip\hubclip-command.exe");
        // Control-C is for the command, whose exit code is still wanted.
        Console.CancelKeyPress += (s, e) => e.Cancel = true;
        try
        {
            using (var running = Process.Start(new ProcessStartInfo(command, Arguments(Environment.CommandLine)) { UseShellExecute = false }))
            {
                running.WaitForExit();
                return running.ExitCode;
            }
        }
        catch (Win32Exception e)
        {
            Console.Error.WriteLine(command + ": " + e.Message);
            return 1;
        }
    }

    /// All after the program's own name, exactly as it was typed.
    static string Arguments(string line)
    {
        var quoted = false;
        var end = 0;
        for (; end < line.Length && (quoted || !char.IsWhiteSpace(line[end])); end++)
            if (line[end] == '"') quoted = !quoted;
        return line.Substring(end).TrimStart();
    }
}

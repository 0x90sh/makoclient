# Keys and buttons of the desktop for DisplayInput on Windows. Reads "down w", "up w" and "focus" and answers each.
# A held key sends its down event again like a keyboard does: the last one pressed, after 500 ms, 30 times a second.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
public static class Keys {
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint type);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string kind, string title);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    static readonly object Lock = new object();
    static byte repeating;
    static DateTime since;
    static byte Code(string name) {
        switch (name) {
            case "Tab": return 0x09;
            case "Escape": return 0x1B;
            case "space": return 0x20;
            case "Shift_L": return 0xA0;
            case "Control_L": return 0xA2;
            default: return (byte) char.ToUpperInvariant(name[0]);
        }
    }
    static void Send(byte vk, bool down) {
        keybd_event(vk, (byte) MapVirtualKey(vk, 0), down ? 0u : 2u, UIntPtr.Zero);
    }
    public static void Repeat() {
        var thread = new Thread(() => {
            while (true) {
                Thread.Sleep(33);
                lock (Lock) {
                    if (repeating != 0 && (DateTime.UtcNow - since).TotalMilliseconds > 500) Send(repeating, true);
                }
            }
        });
        thread.IsBackground = true;
        thread.Start();
    }
    public static string Run(string line) {
        string[] words = line.Split(' ');
        if (words[0] == "focus") {
            IntPtr window = FindWindow(null, "Minecraft 1.8.9");
            bool set = SetForegroundWindow(window);
            return "ok window " + window + " set " + set + " front " + GetForegroundWindow();
        }
        bool down = words[0] == "down";
        if (words[1] == "button1") mouse_event(down ? 2u : 4u, 0, 0, 0, UIntPtr.Zero);
        else if (words[1] == "button3") mouse_event(down ? 8u : 16u, 0, 0, 0, UIntPtr.Zero);
        else lock (Lock) {
            byte vk = Code(words[1]);
            Send(vk, down);
            if (down) { repeating = vk; since = DateTime.UtcNow; }
            else if (repeating == vk) repeating = 0;
        }
        return "ok " + line;
    }
}
'@
[Keys]::Repeat()
while (($line = [Console]::In.ReadLine()) -ne $null) {
    [Console]::Out.WriteLine([Keys]::Run($line))
    [Console]::Out.Flush()
}

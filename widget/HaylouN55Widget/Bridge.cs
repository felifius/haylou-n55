using System;
using System.IO;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Win32.SafeHandles;
using Windows.Data.Json;

namespace HaylouN55Widget
{
    /// Fala com o haylou-n55.exe (que mantém a conexão com o fone).
    /// Primeiro pelo named pipe \\.\pipe\HaylouN55; se não der, por TCP 127.0.0.1:47555.
    /// Protocolo: uma linha de texto ida, uma linha de JSON volta.
    static class Bridge
    {
        const string PipeName = @"\\.\pipe\HaylouN55";
        const int TcpPort = 47555;
        const uint GENERIC_READ = 0x80000000, GENERIC_WRITE = 0x40000000, OPEN_EXISTING = 3;

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern SafeFileHandle CreateFile2(string lpFileName, uint dwDesiredAccess, uint dwShareMode,
            uint dwCreationDisposition, IntPtr pCreateExParams);

        static bool preferTcp;
        public static string LastTransport = "";
        public static string LastError = "";

        public static Task<JsonObject> SendAsync(string command)
        {
            return Task.Run(() =>
            {
                string line = null;
                if (!preferTcp)
                {
                    line = TryPipe(command);
                    if (line == null) { line = TryTcp(command); if (line != null) preferTcp = true; }
                }
                else
                {
                    line = TryTcp(command);
                    if (line == null) { line = TryPipe(command); if (line != null) preferTcp = false; }
                }
                if (line == null) return null;
                try { return JsonObject.Parse(line); }
                catch (Exception e) { LastError = e.Message; return null; }
            });
        }

        static string TryPipe(string command)
        {
            try
            {
                using (var h = CreateFile2(PipeName, GENERIC_READ | GENERIC_WRITE, 0, OPEN_EXISTING, IntPtr.Zero))
                {
                    if (h.IsInvalid)
                    {
                        LastError = "pipe: erro " + Marshal.GetLastWin32Error();
                        return null;
                    }
                    using (var fs = new FileStream(h, FileAccess.ReadWrite, 1, false))
                    {
                        var r = Exchange(fs, command);
                        if (r != null) LastTransport = "pipe";
                        return r;
                    }
                }
            }
            catch (Exception e)
            {
                LastError = "pipe: " + e.Message;
                return null;
            }
        }

        static string TryTcp(string command)
        {
            try
            {
                using (var c = new TcpClient())
                {
                    var t = c.ConnectAsync("127.0.0.1", TcpPort);
                    if (!t.Wait(800) || !c.Connected) { LastError = "tcp: sem resposta"; return null; }
                    c.ReceiveTimeout = 3000;
                    var r = Exchange(c.GetStream(), command);
                    if (r != null) LastTransport = "tcp";
                    return r;
                }
            }
            catch (Exception e)
            {
                LastError = "tcp: " + (e.InnerException ?? e).Message;
                return null;
            }
        }

        static string Exchange(Stream s, string command)
        {
            var data = Encoding.UTF8.GetBytes(command + "\n");
            s.Write(data, 0, data.Length);
            s.Flush();
            var buf = new MemoryStream();
            var one = new byte[512];
            while (true)
            {
                int n = s.Read(one, 0, one.Length);
                if (n <= 0) break;
                int nl = Array.IndexOf(one, (byte)'\n', 0, n);
                if (nl >= 0) { buf.Write(one, 0, nl); break; }
                buf.Write(one, 0, n);
                if (buf.Length > 65536) break;
            }
            return buf.Length == 0 ? null : Encoding.UTF8.GetString(buf.ToArray());
        }
    }
}

using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Security;
using System.Security.Cryptography;
using System.Text;

namespace NMDesktop
{
    internal static class DeviceId
    {
        private const uint RawSmbios = 0x52534D42;

        [DllImport("kernel32.dll")]
        private static extern uint GetSystemFirmwareTable(uint provider, uint table, [Out] byte[] buffer, uint size);

        [DllImport("kernel32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool GetPhysicallyInstalledSystemMemory(out ulong kilobytes);

        internal static string ForCurrentMachine()
        {
            var parts = ReadHardware();
            string cpu = ReadRegistry(@"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString");
            if (cpu.Length != 0) parts.Add("cpu-os:" + cpu);
            ulong installed;
            if (GetPhysicallyInstalledSystemMemory(out installed) && installed > 0)
                parts.Add("memory-total-kib:" + installed.ToString(CultureInfo.InvariantCulture));

            // Keep identical CPU and RAM configurations distinct even when a firmware
            // vendor supplied a placeholder UUID. No raw identifiers leave this process.
            string machineGuid = ReadRegistry(@"SOFTWARE\Microsoft\Cryptography", "MachineGuid");
            if (machineGuid.Length != 0) parts.Add("windows-machine:" + machineGuid);
            else if (!parts.Exists(value => value.StartsWith("machine:", StringComparison.Ordinal)))
                parts.Add("machine-name:" + Environment.MachineName.ToUpperInvariant());
            return FromComponents(parts);
        }

        private static string ReadRegistry(string path, string name)
        {
            try
            {
                using (var key = Registry.LocalMachine.OpenSubKey(path, false))
                    return Normalize(key == null ? null : key.GetValue(name) as string);
            }
            catch (SecurityException) { return ""; }
            catch (UnauthorizedAccessException) { return ""; }
            catch (IOException) { return ""; }
        }

        private static List<string> ReadHardware()
        {
            uint size = GetSystemFirmwareTable(RawSmbios, 0, null, 0);
            if (size < 8 || size > 1024 * 1024) return new List<string>();
            var bytes = new byte[size];
            uint written = GetSystemFirmwareTable(RawSmbios, 0, bytes, size);
            return written == size ? FromSmbios(bytes) : new List<string>();
        }

        internal static List<string> FromSmbios(byte[] buffer)
        {
            var parts = new List<string>();
            if (buffer == null || buffer.Length < 8) return parts;
            uint declared = BitConverter.ToUInt32(buffer, 4);
            if (declared > buffer.Length - 8) return parts;
            int end = 8 + (int)declared;
            for (int offset = 8; offset <= end - 4;)
            {
                int type = buffer[offset], length = buffer[offset + 1];
                if (length < 4 || offset + length > end - 2) break;
                int strings = offset + length;
                int next = strings;
                while (next < end - 1 && (buffer[next] != 0 || buffer[next + 1] != 0)) next++;
                if (next >= end - 1) break;
                if (type == 127) break;
                if (type == 1 && length >= 24)
                {
                    bool anyNonzero = false, anyNonff = false;
                    for (int i = offset + 8; i < offset + 24; i++)
                    {
                        anyNonzero |= buffer[i] != 0;
                        anyNonff |= buffer[i] != 255;
                    }
                    if (anyNonzero && anyNonff) parts.Add("machine:" + BitConverter.ToString(buffer, offset + 8, 16));
                }
                else if (type == 4 && length > 0x10)
                {
                    var cpu = TableString(buffer, strings, next, buffer[offset + 0x10]);
                    if (cpu.Length != 0) parts.Add("cpu:" + cpu);
                }
                else if (type == 17 && length >= 0x0e)
                {
                    int raw = BitConverter.ToUInt16(buffer, offset + 0x0c);
                    if (raw != 0 && raw != 0xffff)
                    {
                        ulong sizeKiB = raw == 0x7fff
                            ? (length >= 0x20 ? (BitConverter.ToUInt32(buffer, offset + 0x1c) & 0x7fffffffu) * 1024UL : 0UL)
                            : (ulong)(raw & 0x7fff) * ((raw & 0x8000) != 0 ? 1UL : 1024UL);
                        var model = length > 0x1a ? TableString(buffer, strings, next, buffer[offset + 0x1a]) : "";
                        parts.Add("dimm-kib:" + sizeKiB.ToString(CultureInfo.InvariantCulture) + ":" + model);
                    }
                }
                offset = next + 2;
            }
            return parts;
        }

        private static string TableString(byte[] buffer, int start, int end, int index)
        {
            if (index == 0) return "";
            for (int current = 1; start < end; current++)
            {
                int stop = start;
                while (stop < end && buffer[stop] != 0) stop++;
                if (current == index) return Normalize(Encoding.ASCII.GetString(buffer, start, stop - start));
                start = stop + 1;
            }
            return "";
        }

        private static string Normalize(string value)
        {
            if (string.IsNullOrWhiteSpace(value)) return "";
            return string.Join(" ", value.Split((char[])null, StringSplitOptions.RemoveEmptyEntries)).ToUpperInvariant();
        }

        internal static string FromComponents(List<string> parts)
        {
            parts.Sort(StringComparer.Ordinal);
            using (var data = new MemoryStream())
            using (var writer = new BinaryWriter(data, Encoding.UTF8))
            using (var sha = SHA256.Create())
            {
                writer.Write("NMdesk/device-number/v1");
                foreach (var part in parts) writer.Write(part);
                writer.Flush();
                var digest = sha.ComputeHash(data.ToArray());
                ulong sample = BitConverter.ToUInt64(digest, 0);
                return (1000000000UL + sample % 9000000000UL).ToString("D10", CultureInfo.InvariantCulture);
            }
        }
    }
}

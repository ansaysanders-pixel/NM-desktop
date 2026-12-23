using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using NMDesktop;

internal static class DeviceIdCheck
{
    private static byte[] Record(int type, int length, string text)
    {
        var data = new byte[length];
        data[0] = (byte)type;
        data[1] = (byte)length;
        if (type == 1) data[8] = 7;
        if (type == 4) data[0x10] = 1;
        if (type == 17)
        {
            data[0x0d] = 64;  // 16,384 MiB
            data[0x1a] = 1;
        }
        using (var bytes = new MemoryStream())
        {
            bytes.Write(data, 0, data.Length);
            if (text != null)
            {
                var encoded = Encoding.ASCII.GetBytes(text);
                bytes.Write(encoded, 0, encoded.Length);
            }
            bytes.WriteByte(0);
            bytes.WriteByte(0);
            return bytes.ToArray();
        }
    }

    private static byte[] Firmware()
    {
        using (var table = new MemoryStream())
        {
            var records = new[] { Record(1, 24, null), Record(4, 20, "Test CPU"), Record(17, 32, "DIMM-16"), Record(127, 4, null) };
            foreach (var record in records) table.Write(record, 0, record.Length);
            var blob = new byte[8 + table.Length];
            BitConverter.GetBytes((int)table.Length).CopyTo(blob, 4);
            table.ToArray().CopyTo(blob, 8);
            return blob;
        }
    }

    public static void Main()
    {
        byte[] raw = Firmware();
        var parts = DeviceId.FromSmbios(raw);
        if (!parts.Contains("cpu:TEST CPU") || !parts.Contains("dimm-kib:16777216:DIMM-16") || parts.Count != 3)
            throw new Exception("Expected CPU, memory and machine components");
        string first = DeviceId.FromComponents(parts);
        parts.Reverse();
        if (first != DeviceId.FromComponents(parts)) throw new Exception("Input order changed the ID");
        raw[16]++;
        if (first == DeviceId.FromComponents(DeviceId.FromSmbios(raw))) throw new Exception("Different firmware machines share this test ID");
        if (DeviceId.FromSmbios(new byte[7]).Count != 0) throw new Exception("Truncated table accepted");
        string local = DeviceId.ForCurrentMachine();
        if (!Regex.IsMatch(local, @"\A[1-9][0-9]{9}\z") || local != DeviceId.ForCurrentMachine())
            throw new Exception("Machine ID must be 10 stable decimal digits");
        Console.WriteLine("Device ID checks passed: firmware parsing, machine distinction, ordering, and 10-digit stability.");
    }
}

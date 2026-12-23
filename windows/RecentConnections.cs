using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace NMDesktop
{
    internal sealed class RecentConnection
    {
        public string Peer, Number, Name, Ticket;
        public DateTimeOffset Time;
        public bool Watch;
        public bool Starred;
        public string Note, Group;
        public byte[] ProtectedCode;

        public override string ToString()
        {
            var label = String.IsNullOrEmpty(Name) ? "设备 " + Peer.Substring(0, 12) + "…" : Name;
            var number = String.IsNullOrEmpty(Number) ? "" : "  " + Number;
            var mark = Starred ? "★ " : "";
            var extra = String.IsNullOrEmpty(Note) ? "" : "  [" + Note + "]";
            var group = String.IsNullOrEmpty(Group) ? "" : "  #" + Group;
            return String.Format("  {0}{1}{2}{3}{4}   {5:MM-dd HH:mm}   {6}", mark, label, number, extra, group, Time.ToLocalTime(), Watch ? "观看" : "远控");
        }
    }

    internal sealed class RecentConnections
    {
        private const int Limit = 12;
        private readonly string path;
        private readonly List<RecentConnection> entries = new List<RecentConnection>();
        public IReadOnlyList<RecentConnection> Entries { get { return entries; } }

        public RecentConnections(string path)
        {
            this.path = path;
            try
            {
                using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read))
                using (var reader = new StreamReader(stream))
                {
                    if (stream.Length > 128 * 1024) return;
                    string line;
                    while (entries.Count < Limit && (line = reader.ReadLine()) != null)
                    {
                        var fields = line.Split('|');
                        DateTimeOffset time;
                        if ((fields.Length != 3 && fields.Length != 7 && fields.Length != 10) || !ValidPeer(fields[0]) ||
                            Find(fields[0]) != null || !DateTimeOffset.TryParseExact(fields[1], "o",
                            CultureInfo.InvariantCulture, DateTimeStyles.None, out time)) continue;
                        var entry = new RecentConnection { Peer = fields[0], Time = time, Watch = fields[2] == "1" };
                        if (fields.Length == 7)
                        {
                            entry.Number = ValidNumber(fields[3]) ? fields[3] : null;
                            if (ValidTicket(fields[5])) entry.Ticket = fields[5];
                            try
                            {
                                var name = Encoding.UTF8.GetString(Convert.FromBase64String(fields[4]));
                                if (ValidName(name)) entry.Name = name;
                                if (fields[6].Length > 0 && fields[6].Length <= 2048)
                                    entry.ProtectedCode = Convert.FromBase64String(fields[6]);
                            }
                            catch (FormatException) {}
                        }
                        if (fields.Length == 10)
                        {
                            entry.Starred = fields[7] == "1";
                            try
                            {
                                var note = Encoding.UTF8.GetString(Convert.FromBase64String(fields[8]));
                                if (ValidText(note, 120)) entry.Note = note;
                                var group = Encoding.UTF8.GetString(Convert.FromBase64String(fields[9]));
                                if (ValidText(group, 60)) entry.Group = group;
                            }
                            catch (FormatException) {}
                        }
                        entries.Add(entry);
                    }
                }
            }
            catch (IOException) {} catch (UnauthorizedAccessException) {}
        }

        public static bool ValidPeer(string value) { return value != null && Regex.IsMatch(value, @"\A[0-9a-f]{64}\z"); }
        public static bool ValidNumber(string value) { return value != null && Regex.IsMatch(value, @"\A[1-9][0-9]{6,9}\z"); }
        public static bool ValidTicket(string value) { return value != null && Regex.IsMatch(value, @"\A[A-Za-z0-9]{1,8192}\z"); }

        private static bool ValidName(string value) { return ValidText(value, 255, true); }

        private static bool ValidText(string value, int maxBytes, bool nonBlank = false)
        {
            if (value == null || Encoding.UTF8.GetByteCount(value) > maxBytes) return false;
            if (nonBlank && String.IsNullOrWhiteSpace(value)) return false;
            foreach (char item in value) if (Char.IsControl(item) || item == '|') return false;
            return true;
        }

        public bool SetMetadata(RecentConnection entry, string note, bool starred, string group)
        {
            if (entry == null || !Object.ReferenceEquals(Find(entry.Peer), entry)) return false;
            if (note != null && !ValidText(note, 120)) return false;
            if (group != null && !ValidText(group, 60)) return false;
            entry.Note = note;
            entry.Starred = starred;
            entry.Group = group;
            return Save();
        }

        public RecentConnection Find(string peer) { return entries.Find(entry => entry.Peer == peer); }

        private static byte[] Entropy(RecentConnection entry) { return Encoding.UTF8.GetBytes("NMDesktop partner v1 " + entry.Peer); }

        public string ReadCode(RecentConnection entry)
        {
            if (entry == null || entry.ProtectedCode == null) return null;
            byte[] plaintext = null;
            try
            {
                plaintext = ProtectedData.Unprotect(entry.ProtectedCode, Entropy(entry), DataProtectionScope.CurrentUser);
                var code = Encoding.ASCII.GetString(plaintext);
                return Regex.IsMatch(code, @"\A[A-Za-z0-9]{8,32}\z") ? code : null;
            }
            catch (CryptographicException) { return null; }
            finally { if (plaintext != null) Array.Clear(plaintext, 0, plaintext.Length); }
        }

        public bool Record(string peer, string ticket, string number, string name, bool watchOnly, string longCode)
        {
            if (!ValidPeer(peer) || !ValidTicket(ticket)) return false;
            var entry = Find(peer) ?? new RecentConnection { Peer = peer };
            entries.Remove(entry);
            entry.Ticket = ticket;
            entry.Time = DateTimeOffset.Now;
            entry.Watch = watchOnly;
            if (ValidNumber(number)) entry.Number = number;
            if (ValidName(name)) entry.Name = name;
            entries.Insert(0, entry);
            if (entries.Count > Limit) entries.RemoveAt(Limit);
            bool protectedOk = true;
            if (longCode != null)
            {
                var plaintext = Encoding.ASCII.GetBytes(longCode);
                try { entry.ProtectedCode = ProtectedData.Protect(plaintext, Entropy(entry), DataProtectionScope.CurrentUser); }
                catch (CryptographicException) { protectedOk = false; }
                finally { Array.Clear(plaintext, 0, plaintext.Length); }
            }
            return Save() && protectedOk;
        }

        public bool ForgetCode(RecentConnection entry)
        {
            var previous = entry.ProtectedCode;
            entry.ProtectedCode = null;
            if (Save()) return true;
            entry.ProtectedCode = previous;
            return false;
        }

        private bool Save()
        {
            string temporary = path + ".tmp";
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                using (var stream = new FileStream(temporary, FileMode.Create, FileAccess.Write, FileShare.None))
                {
                    using (var writer = new StreamWriter(stream, Encoding.UTF8, 1024, true))
                        foreach (var entry in entries)
                            writer.WriteLine("{0}|{1}|{2}|{3}|{4}|{5}|{6}|{7}|{8}|{9}", entry.Peer, entry.Time.ToString("o", CultureInfo.InvariantCulture),
                                entry.Watch ? "1" : "0", entry.Number, Convert.ToBase64String(Encoding.UTF8.GetBytes(entry.Name ?? "")),
                                entry.Ticket, entry.ProtectedCode == null ? "" : Convert.ToBase64String(entry.ProtectedCode),
                                entry.Starred ? "1" : "0",
                                Convert.ToBase64String(Encoding.UTF8.GetBytes(entry.Note ?? "")),
                                Convert.ToBase64String(Encoding.UTF8.GetBytes(entry.Group ?? "")));
                    stream.Flush(true);
                }
                if (File.Exists(path)) File.Replace(temporary, path, null);
                else File.Move(temporary, path);
                return true;
            }
            catch (IOException) { return false; } catch (UnauthorizedAccessException) { return false; }
        }
    }
}

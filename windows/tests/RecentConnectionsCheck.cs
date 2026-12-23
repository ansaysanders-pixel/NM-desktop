using System;
using System.IO;
using NMDesktop;

internal static class RecentConnectionsCheck
{
    private static void Require(bool condition, string message)
    {
        if (!condition) throw new Exception(message);
    }

    private static void Main(string[] args)
    {
        string path = args[0];
        string first = new string('a', 64), second = new string('b', 64);
        string time = DateTimeOffset.UtcNow.ToString("o");
        File.WriteAllText(path, second + "|" + time + "|0");
        var store = new RecentConnections(path);
        Require(store.Find(second) != null, "Old history was discarded");
        const string longCode = "LongTestCode12345";
        Require(store.Record(first, "endpointFirst", "461531696", "测试电脑", false, longCode), "Save failed");
        Require(!File.ReadAllText(path).Contains(longCode), "Plaintext long code written");

        store = new RecentConnections(path);
        var entry = store.Find(first);
        Require(entry.Name == "测试电脑" && entry.Number == "461531696" && entry.Ticket == "endpointFirst",
            "Device details did not survive restart");
        Require(store.ReadCode(entry) == longCode, "Long code did not survive restart");
        store.Find(second).ProtectedCode = entry.ProtectedCode;
        Require(store.ReadCode(store.Find(second)) == null, "Credential can be reused with another endpoint");
        store.Find(second).ProtectedCode = null;

        Require(store.Record(first, "endpointUpdated", "461531696", "新电脑名", false, null), "Updating existing record failed");
        Require(store.Record(second, "endpointSecond", "572642807", "临时连接", true, null), "Temporary connection save failed");
        store = new RecentConnections(path);
        Require(store.Entries.Count == 2 && store.Find(first).Ticket == "endpointUpdated", "New ticket duplicated the endpoint");
        Require(store.ReadCode(store.Find(first)) == longCode, "Temporary session erased saved long code");
        Require(store.Find(second).ProtectedCode == null, "Temporary session saved a credential");
        Require(store.ForgetCode(store.Find(first)), "Could not forget a code");
        store = new RecentConnections(path);
        Require(store.Find(first).Name == "新电脑名" && store.ReadCode(store.Find(first)) == null,
            "Forgetting code removed device metadata or left the code");
        Console.WriteLine("Recent history migration, name/ID, ticket update, DPAPI persistence, endpoint binding, and forget verified.");
    }
}

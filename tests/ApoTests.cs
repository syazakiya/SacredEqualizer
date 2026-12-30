using System;
using System.IO;
using System.Linq;
using System.Text;

namespace SacredEqualizer
{
    internal static class ApoTests
    {
        private const string First = "Device: all\r\nPreamp: -4 dB\r\n";
        private const string Second = "Device: all\r\nPreamp: -2 dB\r\n";
        private const string Include = "Include: SacredEqualizer.txt";

        public static void Run()
        {
            string root = Path.Combine(Path.GetTempPath(), "SacredEqualizer-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(root);
            try
            {
                RoundTrip(root, Encoding.ASCII, "");
                RoundTrip(root, Encoding.GetEncoding(1251), "# Музыка\r\nInclude: other.txt");
                RoundTrip(root, new UTF8Encoding(false), "# 音楽\n# " + Include + "\n");
                RoundTrip(root, Encoding.UTF8, "# Голос\r\nPreamp: 0 dB");
                RoundTrip(root, Encoding.Unicode, "# Звук\r\n");
                RoundTrip(root, Encoding.BigEndianUnicode, "# Звук\nPreamp: 0 dB");
                ConflictsAndEdits(root);
            }
            finally { Directory.Delete(root, true); }
        }

        private static void RoundTrip(string root, Encoding encoding, string text)
        {
            string dir = Directory.CreateDirectory(Path.Combine(root, Guid.NewGuid().ToString("N"))).FullName;
            string config = Path.Combine(dir, "config.txt");
            string profile = Path.Combine(dir, "SacredEqualizer.txt");
            var apo = new Apo(dir);
            Check(!apo.Linked && apo.DirectoryPath == dir, "Неверный каталог или статус до подключения");
            File.WriteAllText(config, text, encoding);
            byte[] original = File.ReadAllBytes(config);
            Reject(() => apo.Update(First));
            Check(!File.Exists(profile) && !apo.Linked, "Update создал профиль до подключения");
            apo.Connect(First);
            byte[] connected = File.ReadAllBytes(config);
            Check(apo.Linked && connected.Take(original.Length).SequenceEqual(original), "Изменено начало config.txt");
            Check(File.ReadAllLines(config, encoding).Count(line => line == Include) == 1, "Ошибка строки Include");
            Check(File.ReadAllText(profile).EndsWith(First, StringComparison.Ordinal), "Профиль не записан");
            apo.Connect(First);
            new Apo(dir).Update(Second);
            Check(File.ReadAllText(profile).EndsWith(Second, StringComparison.Ordinal), "Профиль не обновлён");
            Check(connected.SequenceEqual(File.ReadAllBytes(config)), "Повторное подключение изменило config.txt");
            string backup = Directory.GetFiles(dir, "*.bak").Single();
            Check(original.SequenceEqual(File.ReadAllBytes(backup)), "Повреждена резервная копия");
            apo.Disconnect();
            apo.Disconnect();
            Check(!apo.Linked && original.SequenceEqual(File.ReadAllBytes(config)), "Не восстановлены исходные байты");
            apo.Connect(First);
            Check(apo.Linked && original.SequenceEqual(File.ReadAllBytes(backup)), "Ошибка повторного подключения");
            Check(Directory.GetFiles(dir, "*.tmp").Length == 0, "Остались временные файлы");
        }

        private static void ConflictsAndEdits(string dir)
        {
            string config = Path.Combine(dir, "config.txt");
            string profile = Path.Combine(dir, "SacredEqualizer.txt");
            var apo = new Apo(dir);
            const string manual = "  iNcluDe : \".\\SACREDEQUALIZER.txt\"\r\n";
            File.WriteAllText(config, manual);
            Reject(() => apo.Connect(First));
            apo.Disconnect();
            Check(File.ReadAllText(config) == manual && !File.Exists(profile), "Затронуто ручное подключение");

            File.WriteAllText(config, "# before");
            File.WriteAllText(profile, "user");
            Reject(() => apo.Connect(First));
            Check(!apo.Linked && File.ReadAllText(profile) == "user", "Перезаписан чужой профиль");
            File.Delete(profile);
            apo.Connect(First);
            File.AppendAllText(config, manual + "# after");
            Reject(() => apo.Update(Second));
            apo.Disconnect();
            Check(File.ReadAllText(config) == "# before\r\n" + manual + "# after", "Потеряны правки пользователя");

            File.WriteAllText(config, "# before\n");
            apo.Connect(First);
            File.WriteAllText(profile, "replaced");
            Reject(() => apo.Update(Second));
            apo.Disconnect();
            Check(File.ReadAllText(profile) == "replaced" && !apo.Linked, "Затронут заменённый профиль");
        }

        private static void Reject(Action action)
        {
            try { action(); }
            catch (InvalidOperationException) { return; }
            throw new Exception("Операция должна была быть отклонена");
        }

        private static void Check(bool condition, string message)
        {
            if (!condition) throw new Exception(message);
        }
    }
}

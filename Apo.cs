using System;
using System.IO;
using System.Linq;
using System.Security;
using System.Text;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace SacredEqualizer
{
    internal sealed class Apo
    {
        private const string ProfileName = "SacredEqualizer.txt";
        private const string ProfileHeader = "# Sacred Equalizer: managed profile\r\n";
        private const string Marker = "# Sacred Equalizer: managed include";
        private const string AddedBreak = " (added newline)";
        private const string Include = "Include: " + ProfileName;
        private const string Newline = @"\r\n|\r|\n";
        private static readonly Regex Managed = new Regex(
            @"(?<![^\r\n])" + Regex.Escape(Marker) + "(" + Regex.Escape(AddedBreak) + ")?(?:" +
            Newline + ")" + Regex.Escape(Include) + "(?:" + Newline + @"|\z)");
        private static readonly Regex Includes = new Regex(
            @"(?<![^\r\n])[ \t]*Include[ \t]*:[ \t]*([^\r\n]*)",
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly object Gate = new object();

        public string DirectoryPath { get; }
        private string ConfigPath => Path.Combine(DirectoryPath, "config.txt");
        private string ProfilePath => Path.Combine(DirectoryPath, ProfileName);

        public Apo(string directory)
        {
            DirectoryPath = Path.GetFullPath(directory);
        }

        public static Apo Detect()
        {
            foreach (RegistryView view in new[] { RegistryView.Registry64, RegistryView.Registry32 })
            {
                try
                {
                    using var machine = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, view);
                    using var key = machine.OpenSubKey(@"SOFTWARE\EqualizerAPO");
                    var found = Find(key?.GetValue("ConfigPath") as string)
                             ?? Find(key?.GetValue("InstallPath") as string, "config");
                    if (found != null) return found;
                }
                catch (SecurityException) { }
                catch (UnauthorizedAccessException) { }
                catch (IOException) { }
                catch (ArgumentException) { }
            }

            return Find(Environment.GetEnvironmentVariable("ProgramW6432"), @"EqualizerAPO\config")
                ?? Find(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), @"EqualizerAPO\config")
                ?? Find(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), @"EqualizerAPO\config");
        }

        private static Apo Find(string directory, string subdirectory = "")
        {
            if (string.IsNullOrWhiteSpace(directory) || !Path.IsPathRooted(directory)) return null;
            var path = Path.Combine(directory, subdirectory);
            return File.Exists(Path.Combine(path, "config.txt")) ? new Apo(path) : null;
        }

        // The marker belongs to the include, independently of whether the profile still exists.
        public bool Linked
        {
            get
            {
                lock (Gate)
                    return File.Exists(ConfigPath) && Managed.IsMatch(new Config(ConfigPath).Text);
            }
        }

        public bool Matches(string profile) => File.Exists(ProfilePath) &&
            File.ReadAllText(ProfilePath) == ProfileHeader + profile;

        public void Connect(string profile) => Save(profile, true);
        public void Update(string profile) => Save(profile, false);

        private void Save(string profile, bool allowLink)
        {
            if (string.IsNullOrWhiteSpace(profile) || profile.Any(c => c == '\0' || c > 127))
                throw new ArgumentException("Ожидается непустой профиль Equalizer APO в кодировке ASCII.");

            lock (Gate)
            {
                var config = new Config(ConfigPath);
                int count = Managed.Matches(config.Text).Count;
                if (!allowLink && count == 0)
                    throw new InvalidOperationException("Сначала подключите Sacred Equalizer к Equalizer APO.");
                if (count > 1 || HasOtherInclude(Managed.Replace(config.Text, "")))
                    throw new InvalidOperationException("В config.txt уже есть другое подключение SacredEqualizer.txt. Проверьте строки Include.");

                byte[] previous = null;
                if (File.Exists(ProfilePath))
                {
                    previous = File.ReadAllBytes(ProfilePath);
                    if (!previous.Take(ProfileHeader.Length).SequenceEqual(Encoding.ASCII.GetBytes(ProfileHeader)))
                        throw new InvalidOperationException("Файл SacredEqualizer.txt не принадлежит Sacred Equalizer. Переименуйте его перед подключением.");
                }

                Write(ProfilePath, Encoding.ASCII.GetBytes(ProfileHeader + profile), previous);
                if (count != 0) return;

                string newline = Regex.Match(config.Text, Newline).Value;
                if (newline.Length == 0) newline = "\r\n";
                bool needsBreak = config.Text.Length > 0 && !"\r\n".Contains(config.Text.Last());
                string block = (needsBreak ? newline + Marker + AddedBreak : Marker) + newline + Include + newline;
                config.Save(config.Text + block, backup: true);
            }
        }

        private bool HasOtherInclude(string text)
        {
            foreach (Match line in Includes.Matches(text))
            {
                string name = Regex.Replace(line.Groups[1].Value, @"\s+#.*$", "").Trim().Trim('"');
                if (name.EndsWith(ProfileName, StringComparison.OrdinalIgnoreCase) &&
                    string.Equals(Path.GetFullPath(Path.Combine(DirectoryPath, name)), ProfilePath,
                                  StringComparison.OrdinalIgnoreCase)) return true;
            }
            return false;
        }

        public void Disconnect()
        {
            lock (Gate)
            {
                var config = new Config(ConfigPath);
                string text = config.Text;
                foreach (Match match in Managed.Matches(text).Cast<Match>().Reverse())
                {
                    int start = match.Index;
                    int end = start + match.Length;
                    // Keep a separator if the user appended commands after our block.
                    if (match.Groups[1].Success && end == text.Length && start > 0)
                    {
                        if (text[start - 1] == '\n') start--;
                        if (start > 0 && text[start - 1] == '\r') start--;
                    }
                    text = text.Remove(start, end - start);
                }
                if (text != config.Text) config.Save(text, backup: false);
            }
        }

        private sealed class Config
        {
            private readonly string path;
            private readonly byte[] bytes;
            private readonly Encoding encoding;
            public string Text { get; }

            public Config(string path)
            {
                this.path = path;
                bytes = File.ReadAllBytes(path);
                // With no BOM, Latin-1 maps every byte one-to-one. Only ASCII lines are edited.
                encoding = new Encoding[] {
                    new UTF32Encoding(false, true, true), new UTF32Encoding(true, true, true),
                    new UnicodeEncoding(false, true, true), new UnicodeEncoding(true, true, true),
                    new UTF8Encoding(true, true)
                }.FirstOrDefault(e => bytes.Take(e.GetPreamble().Length).SequenceEqual(e.GetPreamble()))
                    ?? Encoding.GetEncoding(28591);
                int skip = encoding.GetPreamble().Length;
                try { Text = encoding.GetString(bytes, skip, bytes.Length - skip); }
                catch (DecoderFallbackException ex) { throw new InvalidDataException("Повреждена кодировка config.txt.", ex); }
                if (Text.Contains('\0')) throw new InvalidDataException("Неизвестная кодировка config.txt.");
            }

            public void Save(string text, bool backup)
            {
                Write(path, encoding.GetPreamble().Concat(encoding.GetBytes(text)).ToArray(), bytes, backup);
            }
        }

        private static void Write(string path, byte[] data, byte[] previous, bool backup = false)
        {
            string id = Guid.NewGuid().ToString("N");
            string temp = path + "." + id + ".tmp";
            var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None);
            try
            {
                using (stream)
                {
                    stream.Write(data, 0, data.Length);
                    stream.Flush(true);
                }
                if (previous == null)
                {
                    File.Move(temp, path);
                    return;
                }
                if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0 ||
                    !File.ReadAllBytes(path).SequenceEqual(previous))
                    throw new IOException("Файл изменён или является ссылкой: " + path);
                File.Replace(temp, path, backup ? path + ".SacredEqualizer." + id + ".bak" : null);
            }
            finally { File.Delete(temp); }
        }
    }
}

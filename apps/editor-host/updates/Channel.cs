// Compile with the Windows .NET Framework compiler. The only trust anchor is
// the public RSA key embedded into the launcher by the release builder.
using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;

namespace GameEngine.Updates
{
    internal sealed class Item
    {
        public string path { get; set; }
        public string hash { get; set; }
        public long size { get; set; }
    }

    internal sealed class Release
    {
        public int schema { get; set; }
        public string profile { get; set; }
        public string channel { get; set; }
        public string version { get; set; }
        public string notes { get; set; }
        public Item[] files { get; set; }
        public Item[] templates { get; set; }

        internal Version Number
        {
            get
            {
                if (!Regex.IsMatch(version ?? "", @"\A(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){2}\z"))
                    throw new InvalidDataException("Invalid version.");
                return Version.Parse(version);
            }
        }
    }

    internal sealed class Configuration
    {
        public string modulus { get; set; }
        public string exponent { get; set; }
        public Release baseline { get; set; }
    }

    internal sealed class Envelope
    {
        public string manifest { get; set; }
        public string signature { get; set; }
    }

    internal sealed class Candidate
    {
        internal readonly Release Release;
        internal readonly byte[] Signed;
        internal readonly string Id;

        internal Candidate(Release release, byte[] signed)
        {
            Release = release;
            Signed = signed;
            Id = signed == null ? "installed" : Channel.Digest(signed);
        }
    }

    internal sealed class Channel
    {
        internal const int MetadataLimit = 4 * 1024 * 1024;
        internal readonly Configuration Config;
        internal readonly Candidate Installed;
        internal readonly string Identity;
        internal CancellationToken Cancellation { get; set; }
        internal bool Available { get { return !String.IsNullOrEmpty(Config.modulus); } }

        internal Channel(Configuration config)
        {
            Config = config;
            Installed = new Candidate(config.baseline, null);
            Identity = Digest(Encoding.UTF8.GetBytes(config.baseline.profile + "\n" +
                       config.baseline.channel + "\n" + config.modulus + "\n" + config.exponent)).Substring(0, 24);
        }

        internal static T Parse<T>(byte[] data)
        {
            if (data.Length > MetadataLimit) throw new InvalidDataException("Metadata is too large.");
            var serializer = new JavaScriptSerializer { RecursionLimit = 12, MaxJsonLength = MetadataLimit };
            return serializer.Deserialize<T>(new UTF8Encoding(false, true).GetString(data));
        }

        internal static byte[] ReadLimited(Stream input)
        {
            using (var memory = new MemoryStream())
            {
                CopyBounded(input, memory, MetadataLimit);
                return memory.ToArray();
            }
        }

        internal static string Digest(byte[] data)
        {
            using (var sha = SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(data)).Replace("-", "");
        }

        internal static void CheckFile(string path, Item file)
        {
            using (var input = File.OpenRead(path))
            using (var sha = SHA256.Create())
            {
                if (input.Length != file.size || BitConverter.ToString(sha.ComputeHash(input)).Replace("-", "") != file.hash)
                    throw new InvalidDataException("Integrity check failed for " + file.path);
            }
        }

        internal static bool IsDigest(string text)
        {
            return Regex.IsMatch(text ?? "", @"\A[A-F0-9]{64}\z");
        }

        // Walk the validated manifest path from its root before reading any file.
        // Checking the final file alone would miss a junction in a parent folder.
        internal static string LocalPath(string root, string relative)
        {
            string path = root;
            RejectLink(path);
            foreach (var part in relative.Split('/'))
            {
                if (String.IsNullOrEmpty(part) || part == "." || part == ".." ||
                    part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                    throw new InvalidDataException("Invalid update path.");
                path = Path.Combine(path, part);
                RejectLink(path);
            }
            return path;
        }

        private static void RejectLink(string path)
        {
            // A missing component is permitted for new downloads and cache repairs.
            try
            {
                if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
                    throw new InvalidDataException("Linked update files and folders are unsupported.");
            }
            catch (FileNotFoundException) { }
            catch (DirectoryNotFoundException) { }
        }

        private static void ValidateFiles(Release release)
        {
            if (release.files == null || release.files.Length > 8192 ||
                release.templates == null || release.templates.Length > 256 ||
                release.notes == null || release.notes.Length > 8192)
                throw new InvalidDataException("Unsupported release size.");
            var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            long total = 0;
            foreach (var set in new[] { release.files, release.templates })
            {
                foreach (Item item in set)
                {
                    if (item == null) throw new InvalidDataException("Missing file entry.");
                    bool optional = set == release.templates;
                    string name = item.path ?? "";
                    if (!IsDigest(item.hash) || item.size < 0 || item.size > 512L * 1024 * 1024 ||
                        (total += item.size) > 4L * 1024 * 1024 * 1024 || !names.Add(name) || name.Length > 200)
                        throw new InvalidDataException("Invalid file entry.");
                    if (optional)
                    {
                        bool blueprint = Regex.IsMatch(name, @"\Atemplates/[^/]+\.(world|game)blueprint\.json\z");
                        bool asset = Regex.IsMatch(name, @"\Aassets/[^/]+\.(glb|png|wav)\z");
                        if ((!blueprint && !asset) || (blueprint && item.size > 2 * 1024 * 1024))
                            throw new InvalidDataException("Invalid optional download.");
                    }
                    else if (name != "game-engine-editor.exe" && !name.StartsWith("release/", StringComparison.Ordinal))
                        throw new InvalidDataException("Unexpected application file.");
                    foreach (string part in name.Split('/'))
                    {
                        if (part.Length == 0 || part.EndsWith(".") || part.EndsWith(" ") ||
                            part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 || part.Contains("\\") ||
                            Regex.IsMatch(part, @"\A(CON|PRN|AUX|NUL|(COM|LPT)[0-9\u00b9\u00b2\u00b3]) *(\.|\z)",
                                RegexOptions.IgnoreCase | RegexOptions.CultureInvariant))
                            throw new InvalidDataException("Invalid update path.");
                    }
                }
            }
            foreach (string required in new[] { "game-engine-editor.exe", "release/player/game.exe",
                         "release/agent/authoring-agent-worker.exe", "release/agent/bundle.json" })
                if (!names.Contains(required)) throw new InvalidDataException("Incomplete release.");
        }

        internal Candidate Authenticate(byte[] data)
        {
            if (!Available) throw new InvalidOperationException("This build has no signed update channel.");
            var envelope = Parse<Envelope>(data);
            byte[] bytes = Convert.FromBase64String(envelope.manifest);
            byte[] signature = Convert.FromBase64String(envelope.signature);
            using (var rsa = new RSACryptoServiceProvider(new CspParameters(24)))
            {
                rsa.PersistKeyInCsp = false;
                rsa.ImportParameters(new RSAParameters {
                    Modulus = Convert.FromBase64String(Config.modulus),
                    Exponent = Convert.FromBase64String(Config.exponent)
                });
                if (rsa.KeySize < 2048 || !rsa.VerifyData(bytes, "SHA256", signature))
                    throw new InvalidDataException("Release signature is invalid.");
            }
            var release = Parse<Release>(bytes);
            if (release.schema != 1 || release.profile != Config.baseline.profile ||
                release.channel != Config.baseline.channel || release.Number < Config.baseline.Number)
                throw new InvalidDataException("Release does not match this installation or is too old.");
            ValidateFiles(release);
            return new Candidate(release, data);
        }

        private static void CopyBounded(Stream input, Stream output, long limit, CancellationToken token = default(CancellationToken))
        {
            var buffer = new byte[65536];
            int count;
            while ((count = input.Read(buffer, 0, buffer.Length)) != 0)
            {
                token.ThrowIfCancellationRequested();
                limit -= count;
                if (limit < 0) throw new InvalidDataException("Download exceeds its declared size.");
                output.Write(buffer, 0, count);
            }
        }

        private void Transfer(string name, Stream output, long limit)
        {
            string channel = Config.baseline.channel;
            Cancellation.ThrowIfCancellationRequested();
            if (!Available || String.IsNullOrEmpty(channel)) throw new InvalidOperationException("No update channel.");
            if (Regex.IsMatch(channel, @"\A[A-Za-z]:[\\/]"))
            {
                using (var input = File.OpenRead(LocalPath(channel, name))) CopyBounded(input, output, limit, Cancellation);
                return;
            }
            var root = new Uri(channel.TrimEnd('/') + "/", UriKind.Absolute);
            if (root.Scheme != "https" || root.UserInfo != "" || root.Query != "" || root.Fragment != "")
                throw new InvalidDataException("A channel requires HTTPS or a local directory.");
            var request = (HttpWebRequest)WebRequest.Create(new Uri(root, name));
            request.AllowAutoRedirect = false;
            request.Timeout = 15000;
            request.ReadWriteTimeout = 30000;
            ServicePointManager.CheckCertificateRevocationList = true;
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
            using (Cancellation.Register(request.Abort))
            using (var response = (HttpWebResponse)request.GetResponse())
            {
                if (response.StatusCode != HttpStatusCode.OK || response.ContentLength > limit)
                    throw new InvalidDataException("Channel returned an invalid response.");
                using (var stream = response.GetResponseStream()) CopyBounded(stream, output, limit, Cancellation);
            }
        }

        internal Candidate Check(Version current)
        {
            using (var memory = new MemoryStream())
            {
                Transfer("latest.json", memory, MetadataLimit);
                var release = Authenticate(memory.ToArray());
                return release.Release.Number > current ? release : null;
            }
        }

        internal void Download(Item file, string destination)
        {
            using (var output = new FileStream(destination, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                Transfer("objects/" + file.hash, output, file.size);
            CheckFile(destination, file);
        }
    }
}

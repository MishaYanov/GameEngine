using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace GameEngine.Updates
{
    // Keep downloaded versions separate from the user's installed editor and projects.
    // Only the small state file changes when a verified version becomes active.
    internal sealed class Selection
    {
        public string active { get; set; }
        public string previous { get; set; }
        public bool automatic { get; set; }
        public string newest { get; set; }
    }

    internal sealed class Installation
    {
        internal readonly Channel Source;
        private readonly string home, original;
        private Selection state;

        internal Installation(Channel source, string baseDirectory, string cache)
        {
            Source = source;
            original = baseDirectory;
            home = Channel.LocalPath(cache, source.Identity + "/" + source.Config.baseline.version);
            Directory.CreateDirectory(home);
            string stateFile = Channel.LocalPath(home, "selection.json");
            if (File.Exists(stateFile))
            {
                using (var file = File.OpenRead(stateFile))
                    state = Channel.Parse<Selection>(Channel.ReadLimited(file));
                ValidateId(state.active);
                if (state.previous != null) ValidateId(state.previous);
                Version.Parse(state.newest);
            }
            else state = new Selection { active = "installed", newest = source.Config.baseline.version };
        }

        private static void ValidateId(string id)
        {
            if (id != "installed" && !Channel.IsDigest(id)) throw new InvalidDataException("Invalid release selection.");
        }

        private static void EnsureDirectory(string directory)
        {
            if ((File.GetAttributes(directory) & FileAttributes.ReparsePoint) != 0)
                throw new InvalidDataException("Linked update folders are unsupported.");
        }

        private void Save(Selection next)
        {
            string stateFile = Channel.LocalPath(home, "selection.json");
            string temp = Path.Combine(home, Guid.NewGuid().ToString("N") + ".tmp");
            try
            {
                using (var file = new FileStream(temp, FileMode.CreateNew, FileAccess.Write))
                {
                    byte[] bytes = Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(next));
                    file.Write(bytes, 0, bytes.Length);
                    file.Flush(true);
                }
                if (File.Exists(stateFile)) File.Replace(temp, stateFile, null);
                else File.Move(temp, stateFile);
                state = next;
            }
            finally { File.Delete(temp); }
        }

        internal bool Automatic
        {
            get { return state.automatic && Source.Available; }
            set
            {
                Save(new Selection { active = state.active, previous = state.previous,
                    automatic = value && Source.Available, newest = state.newest });
            }
        }

        private string Folder(string id)
        {
            ValidateId(id);
            return id == "installed" ? original : Channel.LocalPath(home, id);
        }

        private Candidate Read(string id)
        {
            if (id == "installed") return Source.Installed;
            string folder = Folder(id);
            EnsureDirectory(folder);
            using (var file = File.OpenRead(Channel.LocalPath(folder, "release.signed")))
            {
                var item = Source.Authenticate(Channel.ReadLimited(file));
                if (item.Id != id) throw new InvalidDataException("Release metadata was replaced.");
                return item;
            }
        }

        internal Candidate Current { get { return Read(state.active); } }
        internal bool CanRollback { get { return state.previous != null; } }
        internal Candidate Check() { return Source.Check(Current.Release.Number); }

        internal void CheckAtStartup()
        {
            if (!Automatic) return;
            Candidate latest = Source.Check(Version.Parse(state.newest));
            if (latest != null) Install(latest);
        }

        internal static void VerifyAt(string root, Candidate candidate, CancellationToken token = default(CancellationToken))
        {
            EnsureDirectory(root);
            var expected = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var file in candidate.Release.files)
            {
                token.ThrowIfCancellationRequested();
                string path = Channel.LocalPath(root, file.path);
                expected.Add(path);
                Channel.CheckFile(path, file);
            }
            if (!File.Exists(Channel.LocalPath(root, "game-engine-editor.exe")))
                throw new InvalidDataException("The editor is missing.");
            if (candidate.Signed == null) return;
            string signed = Path.Combine(root, "release.signed");
            expected.Add(signed);
            var pending = new Stack<string>();
            pending.Push(root);
            while (pending.Count > 0)
            {
                token.ThrowIfCancellationRequested();
                foreach (var path in Directory.EnumerateFileSystemEntries(pending.Pop()))
                {
                    var attrs = File.GetAttributes(path);
                    if ((attrs & FileAttributes.ReparsePoint) != 0) throw new InvalidDataException("Linked update file.");
                    if ((attrs & FileAttributes.Directory) != 0) pending.Push(path);
                    else if (!expected.Contains(path)) throw new InvalidDataException("Unexpected file in the update.");
                }
            }
            using (var file = File.OpenRead(signed))
                if (Channel.Digest(Channel.ReadLimited(file)) != candidate.Id)
                    throw new InvalidDataException("Cached release metadata is damaged.");
        }

        private bool CanReuse(string folder, Candidate expected)
        {
            // Verify against the newly authenticated manifest, including the cached
            // envelope itself. Do not parse or trust a damaged copy to plan repairs.
            try { VerifyAt(folder, expected, Source.Cancellation); return true; }
            catch (InvalidDataException) { return false; }
            catch (FileNotFoundException) { return false; }
            catch (DirectoryNotFoundException) { return false; }
        }

        internal string Verify()
        {
            var item = Current;
            string folder = Folder(item.Id);
            VerifyAt(folder, item, Source.Cancellation);
            return Path.Combine(folder, "game-engine-editor.exe");
        }

        internal int Install(Candidate input)
        {
            // Re-read signed bytes rather than trusting the UI's preview.
            var next = Source.Authenticate(input.Signed);
            if (next.Release.Number <= Current.Release.Number) throw new InvalidDataException("Stale release.");
            string destination = Folder(next.Id);
            int downloads = 0;
            bool cached = Directory.Exists(destination);
            if (cached) EnsureDirectory(destination);
            if (!cached || !CanReuse(destination, next))
            {
                string scratch = Path.Combine(home, Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(scratch);
                try
                {
                    foreach (var file in next.Release.files)
                    {
                        Source.Cancellation.ThrowIfCancellationRequested();
                        string path = Channel.LocalPath(scratch, file.path);
                        Directory.CreateDirectory(Path.GetDirectoryName(path));
                        string existing = Channel.LocalPath(Folder(state.active), file.path);
                        if (File.Exists(existing))
                        {
                            try { Channel.CheckFile(existing, file); File.Copy(existing, path); continue; }
                            catch (InvalidDataException) { /* The file changed in this release. */ }
                        }
                        Source.Download(file, path);
                        downloads++;
                    }
                    File.WriteAllBytes(Path.Combine(scratch, "release.signed"), next.Signed);
                    VerifyAt(scratch, next, Source.Cancellation);
                    Source.Cancellation.ThrowIfCancellationRequested();
                    // Move the damaged copy aside only once the replacement is
                    // complete. Keep the current editor and selection untouched.
                    string quarantine = Path.Combine(home, "damaged-" + Guid.NewGuid().ToString("N"));
                    if (cached)
                    {
                        EnsureDirectory(destination);
                        Directory.Move(destination, quarantine);
                    }
                    try { Directory.Move(scratch, destination); }
                    catch
                    {
                        if (cached && !Directory.Exists(destination)) Directory.Move(quarantine, destination);
                        throw;
                    }
                }
                finally { if (Directory.Exists(scratch)) Directory.Delete(scratch, true); }
                VerifyAt(destination, next, Source.Cancellation);
            }
            Source.Cancellation.ThrowIfCancellationRequested();
            Save(new Selection { active = next.Id, previous = state.active, automatic = state.automatic,
                newest = next.Release.Number > Version.Parse(state.newest) ? next.Release.version : state.newest });
            return downloads;
        }

        internal void Rollback()
        {
            if (!CanRollback) throw new InvalidOperationException("There is no previous version.");
            var previous = Read(state.previous);
            VerifyAt(Folder(previous.Id), previous, Source.Cancellation);
            Save(new Selection { active = previous.Id, previous = state.active, automatic = false, newest = state.newest });
        }

        internal string Templates()
        {
            Candidate selected = Current;
            if (selected.Release.templates.Length == 0) throw new InvalidOperationException("No templates available.");
            string root = Channel.LocalPath(home, "templates-" + selected.Id);
            Directory.CreateDirectory(root);
            EnsureDirectory(root);
            foreach (var file in selected.Release.templates)
            {
                Source.Cancellation.ThrowIfCancellationRequested();
                string target = Channel.LocalPath(root, Path.GetFileName(file.path));
                if (File.Exists(target)) { Channel.CheckFile(target, file); continue; }
                string temp = Path.Combine(root, Guid.NewGuid().ToString("N") + ".tmp");
                try { Source.Download(file, temp); File.Move(temp, target); }
                finally { File.Delete(temp); }
            }
            return root;
        }
    }
}

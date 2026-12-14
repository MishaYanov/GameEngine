using System;
using System.IO;
using System.Linq;
using System.Threading;

namespace GameEngine.Updates
{
    internal static class Check
    {
        private static int passed;

        private static void Expect(bool result, string name)
        {
            if (!result) throw new Exception("Failed: " + name);
            passed++;
        }

        private static void Reject(Action operation, string name)
        {
            try { operation(); }
            catch (InvalidDataException) { passed++; return; }
            throw new Exception("Should have rejected " + name);
        }

        public static int Main(string[] args)
        {
            try
            {
                string root = args[0];
                string settings = Path.Combine(root, "channel.json");
                var config = Channel.Parse<Configuration>(File.ReadAllBytes(settings));
                var source = new Channel(config);
                string cache = Path.Combine(root, "versions");
                string original = Path.Combine(root, "Editor");
                var install = new Installation(source, original, cache);
                Expect(install.Verify() == Path.Combine(original, "game-engine-editor.exe"), "baseline");
                Expect(!install.Automatic && !install.CanRollback, "opt in");
                var review = install.Check();
                Expect(review.Release.version == "1.1.1" && review.Release.notes == "New player", "signed release notes");
                Expect(!File.Exists(Path.Combine(cache, "selection.json")), "checking does not select a version");
                Reject(delegate { source.Authenticate(File.ReadAllBytes(Path.Combine(root, "wrong.json"))); }, "wrong profile");
                Reject(delegate { source.Authenticate(File.ReadAllBytes(Path.Combine(root, "invalid.json"))); }, "invalid signature");
                Reject(delegate { source.Authenticate(File.ReadAllBytes(Path.Combine(root, "path.json"))); }, "invalid path");
                Reject(delegate { source.Authenticate(File.ReadAllBytes(Path.Combine(root, "reserved.json"))); }, "reserved name");
                Reject(delegate { Channel.LocalPath(root, "redirected/Forest.glb"); }, "junction below root");
                Reject(delegate { new Installation(source, original, Path.Combine(root, "redirected")); }, "redirected cache");
                Expect(!Directory.Exists(Path.Combine(root, "templates", source.Identity)), "redirected cache left alone");
                source.Cancellation = new CancellationToken(true);
                bool cancelled = false;
                try { install.Install(review); }
                catch (OperationCanceledException) { cancelled = true; }
                Expect(cancelled && install.Current.Id == "installed", "cancel preserves current selection");
                source.Cancellation = CancellationToken.None;

                string player = review.Release.files.Single(file => file.path == "release/player/game.exe").hash;
                string blob = Path.Combine(config.baseline.channel, "objects", player);
                byte[] content = File.ReadAllBytes(blob);
                File.WriteAllText(blob, "bad");
                Reject(delegate { install.Install(review); }, "modified player");
                Expect(install.Current.Id == "installed" && !install.CanRollback, "failed update preserves selection");
                File.WriteAllBytes(blob, content);
                Expect(install.Install(review) == 1, "reuses unchanged files");
                var reopened = new Installation(source, original, cache);
                Expect(reopened.Current.Id == review.Id && reopened.Check() == null, "installed and current");
                Expect(File.Exists(reopened.Verify()), "reopen and verify");
                Reject(delegate { reopened.Install(review); }, "replay");
                string templates = reopened.Templates();
                Expect(File.ReadAllText(Path.Combine(templates, "Forest.worldblueprint.json")) == "{}", "optional templates");
                Expect(File.ReadAllText(Path.Combine(templates, "Forest.glb")) == "tree", "optional asset pack");
                Expect(!File.Exists(Path.Combine(templates, "ignored.txt")), "only approved asset types");
                File.WriteAllText(Path.Combine(templates, "Forest.glb"), "damaged");
                Reject(delegate { reopened.Templates(); }, "unexpected asset content");
                reopened.Automatic = true;
                reopened.Rollback();
                Expect(reopened.Current.Id == "installed" && !reopened.Automatic, "rollback");
                reopened.Automatic = true;
                reopened.CheckAtStartup();
                Expect(reopened.Current.Id == "installed", "respect rollback after opting in again");
                reopened.Rollback();
                Expect(reopened.Current.Id == review.Id, "switch back");
                string executable = reopened.Verify();
                File.WriteAllText(executable, "bad");
                Reject(delegate { reopened.Verify(); }, "tampered cached version");
                reopened.Rollback();
                Expect(reopened.Current.Id == "installed", "rollback after integrity failure");
                string versionsRoot = Directory.GetParent(Path.GetDirectoryName(executable)).FullName;
                File.WriteAllText(blob, "bad");
                Reject(delegate { reopened.Install(reopened.Check()); }, "damaged replacement");
                Expect(File.ReadAllText(executable) == "bad" && reopened.Current.Id == "installed" &&
                       !Directory.EnumerateDirectories(versionsRoot, "damaged-*").Any(), "failed repair leaves the cache untouched");
                File.WriteAllBytes(blob, content);
                Expect(reopened.Install(reopened.Check()) == 1 && reopened.Current.Id == review.Id, "reapply after rollback");
                Expect(File.ReadAllText(reopened.Verify()) == "test editor", "repaired executable verified");
                string quarantine = Directory.EnumerateDirectories(versionsRoot, "damaged-*").Single();
                Expect(File.ReadAllText(Path.Combine(quarantine, "game-engine-editor.exe")) == "bad", "corrupt directory preserved");
                reopened.Rollback();
                Expect(reopened.Install(reopened.Check()) == 0, "healthy cache requires no transfers");
                reopened.Rollback();
                File.WriteAllText(Path.Combine(Path.GetDirectoryName(executable), "release.signed"), "broken");
                Expect(reopened.Install(reopened.Check()) == 1 && reopened.Verify() == executable, "corrupt metadata replaced");
                var automatic = new Installation(source, original, Path.Combine(root, "automatic"));
                automatic.Automatic = true;
                automatic.CheckAtStartup();
                Expect(automatic.Current.Id == review.Id && File.Exists(automatic.Verify()), "automatic update");
                var disabledConfig = Channel.Parse<Configuration>(File.ReadAllBytes(settings));
                disabledConfig.modulus = null;
                var disabled = new Installation(new Channel(disabledConfig), original, Path.Combine(root, "disabled"));
                disabled.Automatic = true;
                disabled.CheckAtStartup();
                Expect(!disabled.Automatic && disabled.Current.Id == "installed", "local build stays offline");
                Console.WriteLine("{0} update assertions passed.", passed);
                return 0;
            }
            catch (Exception error)
            {
                Console.Error.WriteLine(error);
                return 1;
            }
        }
    }
}

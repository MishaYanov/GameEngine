using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace GameEngine.Updates
{
    internal sealed class Launcher : Form
    {
        private readonly Installation install;
        private readonly Label title = new Label();
        private readonly Label status = new Label();
        private readonly TextBox notes = new TextBox();
        private readonly CheckBox automatic = new CheckBox();
        private readonly Button launch, check, apply, rollback, templates, verify;
        private readonly Button cancel = new Button { Text = "Cancel", AutoSize = true, Padding = new Padding(7, 4, 7, 4) };
        private Candidate review;
        private CancellationTokenSource pending;
        private bool busy;
        private bool closing;

        private static void StyleButton(Button button, bool primary)
        {
            if (SystemInformation.HighContrast) return;
            bool active = primary && button.Enabled;
            button.FlatStyle = FlatStyle.Flat;
            button.BackColor = active ? Color.FromArgb(104, 214, 190) : Color.FromArgb(48, 54, 63);
            button.ForeColor = active ? Color.FromArgb(18, 31, 28) : Color.WhiteSmoke;
            button.FlatAppearance.BorderColor = active ? Color.FromArgb(104, 214, 190) : Color.FromArgb(77, 85, 98);
            button.FlatAppearance.MouseOverBackColor = active ? Color.FromArgb(140, 234, 213) : Color.FromArgb(65, 74, 85);
        }

        private Button ActionButton(string label, FlowLayoutPanel host, Func<string> action)
        {
            var button = new Button { Text = label, AutoSize = true, Padding = new Padding(7, 4, 7, 4) };
            button.Click += delegate { Run(action); };
            host.Controls.Add(button);
            return button;
        }

        private async void Run(Func<string> operation)
        {
            if (busy) return;
            pending = new CancellationTokenSource();
            install.Source.Cancellation = pending.Token;
            busy = true;
            SetControls();
            status.Text = "Working…";
            try { status.Text = await Task.Run(operation); }
            catch (Exception error)
            {
                review = null;
                status.Text = pending.IsCancellationRequested ? "Cancelled. The current version is unchanged." : error.Message;
            }
            finally
            {
                install.Source.Cancellation = CancellationToken.None;
                pending.Dispose();
                pending = null;
                busy = false;
                SetControls();
                if (closing) Close();
            }
        }

        private void SetControls()
        {
            cancel.Visible = busy;
            if (busy)
            {
                check.Enabled = apply.Enabled = rollback.Enabled = templates.Enabled =
                    verify.Enabled = launch.Enabled = automatic.Enabled = false;
                StyleButton(launch, false);
                return;
            }
            bool available = install.Source.Available;
            check.Enabled = check.Visible = available;
            automatic.Enabled = automatic.Visible = available;
            automatic.Checked = install.Automatic;
            rollback.Enabled = rollback.Visible = install.CanRollback;
            apply.Enabled = apply.Visible = review != null;
            try
            {
                var current = install.Current;
                title.Text = "Game Engine    " + current.Release.version;
                notes.Text = review != null
                    ? "Available   " + review.Release.version + Environment.NewLine + Environment.NewLine + review.Release.notes
                    : current.Release.notes;
                notes.Select(0, 0);
                templates.Enabled = templates.Visible = current.Release.templates.Length > 0;
                verify.Enabled = launch.Enabled = true;
                StyleButton(launch, true);
            }
            catch (Exception error)
            {
                verify.Enabled = launch.Enabled = templates.Enabled = false;
                status.Text = error.Message;
            }
        }

        private Launcher(Installation installation)
        {
            install = installation;
            Text = "Game Engine Launcher";
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            Font = new Font("Segoe UI", 10);
            AutoScaleMode = AutoScaleMode.Dpi;
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(680, install.Source.Available ? 430 : 340);
            MinimumSize = new Size(540, 350);
            if (!SystemInformation.HighContrast)
            {
                BackColor = Color.FromArgb(33, 37, 43);
                ForeColor = Color.FromArgb(228, 234, 241);
            }
            var page = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, Padding = new Padding(18) };
            page.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            foreach (var size in new[] { 46, 26, 0, 48, -1, -1, -1 })
                page.RowStyles.Add(size == 0 ? new RowStyle(SizeType.Percent, 100) :
                    size < 0 ? new RowStyle(SizeType.AutoSize) : new RowStyle(SizeType.Absolute, size));
            Controls.Add(page);
            title.Font = new Font(Font.FontFamily, 16, FontStyle.Bold);
            title.Dock = status.Dock = notes.Dock = DockStyle.Fill;
            status.TextAlign = ContentAlignment.MiddleLeft;
            notes.ReadOnly = notes.Multiline = true;
            notes.TabStop = true;
            notes.AccessibleName = "Release notes";
            notes.ScrollBars = ScrollBars.Vertical;
            notes.BackColor = SystemInformation.HighContrast ? SystemColors.Window : Color.FromArgb(43, 48, 55);
            notes.ForeColor = SystemInformation.HighContrast ? SystemColors.WindowText : ForeColor;
            notes.BorderStyle = BorderStyle.None;
            var notePanel = new Panel { Padding = new Padding(10), Dock = DockStyle.Fill, BackColor = notes.BackColor };
            notePanel.Controls.Add(notes);
            automatic.Text = "Automatically update when this launcher opens";
            automatic.AutoSize = true;
            automatic.Click += delegate
            {
                bool enabled = automatic.Checked;
                Run(delegate { install.Automatic = enabled; return enabled ? "Automatic updates enabled." : "Automatic updates off."; });
            };
            page.Controls.Add(title);
            page.Controls.Add(new Label { Text = "Release notes", AutoSize = true, Font = new Font(Font, FontStyle.Bold) });
            page.Controls.Add(notePanel);
            page.Controls.Add(status);
            page.Controls.Add(automatic);
            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true };
            var primary = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true };
            page.Controls.Add(actions);
            page.Controls.Add(primary);
            check = ActionButton("Check for updates", actions, delegate
            {
                review = install.Check();
                return review == null ? "Up to date." : "Review the changes before updating.";
            });
            apply = ActionButton("Apply update", actions, delegate
            {
                int count = install.Install(review);
                review = null;
                return "Update verified. Downloaded " + count + " changed files.";
            });
            rollback = ActionButton("Switch to previous version", actions, delegate
            {
                install.Rollback();
                review = null;
                return "Version switched. Automatic updates are off.";
            });
            launch = ActionButton("Open Editor", primary, delegate
            {
                string file = install.Verify();
                Process.Start(new ProcessStartInfo(file) { UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(file) });
                return "Editor started.";
            });
            verify = ActionButton("Verify files", primary, delegate
            {
                install.Verify();
                var selected = install.Current;
                if (selected.Signed != null) return "Signed release verified.";
                return Array.Exists(selected.Release.files, entry => entry.path == "game-engine-editor.exe")
                    ? "Editor and bundled resources verified." : "Bundled resources verified. Editor executable present.";
            });
            templates = ActionButton("Get templates and assets", primary, delegate
            {
                string folder = install.Templates();
                Process.Start(new ProcessStartInfo(folder) { UseShellExecute = true });
                return "Import blueprints in either builder, or open Assets to import models, images and audio.";
            });
            cancel.Click += delegate { if (pending != null) pending.Cancel(); };
            primary.Controls.Add(cancel);
            foreach (var button in new[] { check, apply, rollback, templates, verify, cancel })
                StyleButton(button, false);
            AcceptButton = launch;
            status.Text = install.Source.Available ? "Choose Check for updates to review a release." : "Local build. No update channel configured.";
            SetControls();
            Shown += delegate
            {
                launch.Focus();
                if (install.Automatic) Run(delegate { install.CheckAtStartup(); return "Automatic check complete."; });
            };
            FormClosing += delegate(object sender, FormClosingEventArgs e)
            {
                if (busy && e.CloseReason == CloseReason.UserClosing)
                {
                    e.Cancel = closing = true;
                    pending.Cancel();
                }
            };
        }

        [STAThread]
        public static int Main(string[] args)
        {
            bool test = args.Length == 1 && args[0] == "--verify";
            try
            {
                Configuration config;
                using (var file = Assembly.GetExecutingAssembly().GetManifestResourceStream("channel.json"))
                    config = Channel.Parse<Configuration>(Channel.ReadLimited(file));
                var source = new Channel(config);
                if (test)
                {
                    Installation.VerifyAt(AppDomain.CurrentDomain.BaseDirectory, source.Installed);
                    return 0;
                }
                if (args.Length != 0) return 2;
                string home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "GameEngine", "Updates");
                bool created;
                using (var gate = new Mutex(true, @"Local\GameEngineUpdates." + source.Identity, out created))
                {
                    if (!created) throw new InvalidOperationException("The launcher is already open.");
                    var installation = new Installation(source, AppDomain.CurrentDomain.BaseDirectory, home);
                    Application.EnableVisualStyles();
                    Application.SetCompatibleTextRenderingDefault(false);
                    Application.Run(new Launcher(installation));
                    return 0;
                }
            }
            catch (Exception error)
            {
                if (!test) MessageBox.Show(error.Message, "Game Engine Launcher", MessageBoxButtons.OK, MessageBoxIcon.Error);
                return 1;
            }
        }
    }
}

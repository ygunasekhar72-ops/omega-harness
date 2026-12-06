using System.Diagnostics;
using System.Net.Sockets;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace OmegaDesktop;

/// <summary>
/// Native window shell for the local OMEGA interface.
/// No agent logic lives here: the page talks to the loopback CLI service,
/// which this host starts, supervises and stops.
/// </summary>
public sealed class MainForm : Form
{
    private const int Port = 8766;
    private const string PageUrl = "http://127.0.0.1:8766/omega-desktop.html";

    private readonly WebView2 _web = new() { Dock = DockStyle.Fill };
    private readonly Label _status = new()
    {
        Dock = DockStyle.Fill,
        TextAlign = ContentAlignment.MiddleCenter,
        Font = new Font("Segoe UI", 11f),
        ForeColor = Color.FromArgb(110, 105, 98),
        Text = "Starting the local OMEGA service…",
    };
    private readonly Panel _splash = new() { Dock = DockStyle.Fill };
    private Process? _server;

    public MainForm()
    {
        Text = "OMEGA";
        Width = 1360;
        Height = 880;
        MinimumSize = new Size(900, 620);
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = Color.FromArgb(247, 246, 242);
        Icon = LoadIcon();

        _splash.Controls.Add(_status);
        Controls.Add(_web);
        Controls.Add(_splash);
        _web.Visible = false;

        FormClosing += (_, _) => StopServer();
        Shown += async (_, _) => await BootAsync();
    }

    private static Icon? LoadIcon()
    {
        try
        {
            var path = Path.Combine(AppContext.BaseDirectory, "omega.ico");
            return File.Exists(path) ? new Icon(path) : null;
        }
        catch
        {
            return null;  // a missing icon must not block the window
        }
    }

    private async Task BootAsync()
    {
        try
        {
            if (!PortOpen())
            {
                if (!StartServer())
                {
                    Fail("Could not start the local OMEGA service.\n\n" +
                         "Expected: python scripts\\local_ui_server.py in the project root.");
                    return;
                }
                if (!await WaitForPortAsync(TimeSpan.FromSeconds(30)))
                {
                    Fail("The local service started but never opened port " + Port + ".");
                    return;
                }
            }

            var env = await CoreWebView2Environment.CreateAsync(
                browserExecutableFolder: null,
                userDataFolder: Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "OMEGA", "WebView2"),
                options: BuildEnvironmentOptions());

            await _web.EnsureCoreWebView2Async(env);
            ConfigureWebView();

            _web.Visible = true;
            _splash.Visible = false;
            _web.CoreWebView2.Navigate(PageUrl);
        }
        catch (Exception ex)
        {
            Fail("The interface could not start.\n\n" + ex.Message);
        }
    }

    private void ConfigureWebView()
    {
        var core = _web.CoreWebView2;
        core.Settings.AreDefaultContextMenusEnabled = false;
        core.Settings.AreDevToolsEnabled = false;
        core.Settings.IsStatusBarEnabled = false;
        core.Settings.IsZoomControlEnabled = false;
        core.Settings.AreBrowserAcceleratorKeysEnabled = true;

        // Keep navigation inside the local service; open anything else in the
        // user's real browser instead of hijacking the app window.
        core.NavigationStarting += (_, e) =>
        {
            if (e.Uri.StartsWith("http://127.0.0.1:" + Port, StringComparison.OrdinalIgnoreCase)
                || e.Uri.StartsWith("about:", StringComparison.OrdinalIgnoreCase))
            {
                return;
            }
            e.Cancel = true;
            OpenExternal(e.Uri);
        };

        core.NewWindowRequested += (_, e) =>
        {
            e.Handled = true;
            OpenExternal(e.Uri);
        };

        core.NavigationCompleted += (_, e) =>
        {
            if (!e.IsSuccess) Fail("The interface failed to load: " + e.WebErrorStatus);
        };
    }

    /// <summary>
    /// Remote debugging is off unless OMEGA_WEBVIEW_DEBUG is set, so a normal
    /// launch opens no debugging port.
    /// </summary>
    private static CoreWebView2EnvironmentOptions BuildEnvironmentOptions()
    {
        var options = new CoreWebView2EnvironmentOptions();
        var debug = Environment.GetEnvironmentVariable("OMEGA_WEBVIEW_DEBUG");
        if (!string.IsNullOrWhiteSpace(debug))
        {
            options.AdditionalBrowserArguments = "--remote-debugging-port=" + debug.Trim();
        }
        return options;
    }

    private static void OpenExternal(string uri)
    {
        try
        {
            if (uri.StartsWith("http://", StringComparison.OrdinalIgnoreCase)
                || uri.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
            {
                Process.Start(new ProcessStartInfo(uri) { UseShellExecute = true });
            }
        }
        catch
        {
            // A blocked external link is not worth interrupting the session.
        }
    }

    private void Fail(string message)
    {
        _splash.Visible = true;
        _web.Visible = false;
        _status.Text = message;
        _status.ForeColor = Color.FromArgb(150, 60, 50);
    }

    private static bool PortOpen()
    {
        try
        {
            using var client = new TcpClient();
            client.Connect("127.0.0.1", Port);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static async Task<bool> WaitForPortAsync(TimeSpan timeout)
    {
        var deadline = DateTime.UtcNow + timeout;
        while (DateTime.UtcNow < deadline)
        {
            if (PortOpen()) return true;
            await Task.Delay(250);
        }
        return false;
    }

    private bool StartServer()
    {
        var root = FindProjectRoot();
        if (root is null) return false;

        var script = Path.Combine(root, "scripts", "local_ui_server.py");
        if (!File.Exists(script)) return false;

        var log = Path.Combine(Path.GetTempPath(), "omega-desktop-server.log");
        var info = new ProcessStartInfo("python")
        {
            WorkingDirectory = root,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        info.ArgumentList.Add(script);

        try
        {
            _server = Process.Start(info);
            if (_server is null) return false;
            // Drain the pipes so a chatty server can never block on a full buffer.
            _server.OutputDataReceived += (_, _) => { };
            _server.ErrorDataReceived += (_, _) => { };
            _server.BeginOutputReadLine();
            _server.BeginErrorReadLine();
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>Walks up from the executable looking for the service script.</summary>
    private static string? FindProjectRoot()
    {
        foreach (var candidate in new[]
                 {
                     AppContext.BaseDirectory,
                     Environment.CurrentDirectory,
                     AppDomain.CurrentDomain.BaseDirectory,
                 })
        {
            var dir = new DirectoryInfo(candidate);
            for (var i = 0; i < 8 && dir is not null; i++, dir = dir.Parent)
            {
                if (IsProjectRoot(dir.FullName)) return dir.FullName;
            }
        }

        // A copy of the shell installed elsewhere can point at the checkout.
        var hint = Environment.GetEnvironmentVariable("OMEGA_HOME");
        if (!string.IsNullOrWhiteSpace(hint) && IsProjectRoot(hint)) return hint;

        return null;
    }

    private static bool IsProjectRoot(string path) =>
        File.Exists(Path.Combine(path, "scripts", "local_ui_server.py"))
        && Directory.Exists(Path.Combine(path, "crates"));

    private void StopServer()
    {
        // Only a server this host started is ever stopped; one that was
        // already running belongs to the user.
        if (_server is { HasExited: false })
        {
            try { _server.Kill(entireProcessTree: true); } catch { }
        }
        _server?.Dispose();
        _server = null;
    }
}

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new MainForm());
    }
}

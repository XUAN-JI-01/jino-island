using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

internal sealed class Setup
{
    private readonly Window window;
    private readonly string installer;
    private readonly DispatcherTimer timer = new DispatcherTimer();
    private readonly Button install, toggle, dismiss;
    private readonly TextBox folder;
    private readonly CheckBox startup;
    private readonly FrameworkElement options, progressArea;
    private readonly TextBlock status;
    private readonly Border fill;
    private readonly Image runner;
    private Process worker;
    private Semaphore progress;
    private bool finished;
    private int percent;
    private int result = 1;

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length != 3) return 2;
        try
        {
            Setup setup = new Setup(args);
            setup.window.ShowDialog();
            return setup.result;
        }
        catch (Exception ex)
        {
            MessageBox.Show("无法打开安装界面。\n" + ex.Message, "Jino的小岛");
            return 1;
        }
    }

    private T Control<T>(string name) where T : FrameworkElement
    {
        return (T)window.FindName(name);
    }

    private Setup(string[] args)
    {
        installer = args[0];
        Assembly app = Assembly.GetExecutingAssembly();
        using (Stream xaml = app.GetManifestResourceStream("Setup.xaml"))
            window = (Window)XamlReader.Load(xaml);
        window.Language = System.Windows.Markup.XmlLanguage.GetLanguage("zh-CN");
        install = Control<Button>("Install");
        toggle = Control<Button>("Toggle");
        dismiss = Control<Button>("Dismiss");
        folder = Control<TextBox>("Folder");
        startup = Control<CheckBox>("Startup");
        options = Control<FrameworkElement>("Options");
        progressArea = Control<FrameworkElement>("ProgressArea");
        status = Control<TextBlock>("Status");
        fill = Control<Border>("Fill");
        runner = Control<Image>("Runner");
        using (Stream art = app.GetManifestResourceStream("Mark.png"))
        {
            BitmapFrame full = BitmapFrame.Create(art, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
            window.Icon = full;
            int top = full.PixelHeight / 4;
            CroppedBitmap face = new CroppedBitmap(full, new Int32Rect(0, top, full.PixelWidth, full.PixelHeight - 2 * top));
            Control<Image>("Mark").Source = face;
            runner.Source = face;
        }
        folder.Text = Path.GetFullPath(args[1]);
        startup.IsChecked = args[2] == "1";
        install.Click += delegate { if (finished) Launch(); else BeginInstall(); };
        dismiss.Click += delegate { window.Close(); };
        toggle.Click += delegate { Expand(options.Visibility != Visibility.Visible); };
        Control<Button>("Browse").Click += delegate
        {
            using (Forms.FolderBrowserDialog dialog = new Forms.FolderBrowserDialog())
            {
                dialog.Description = "选择 Jino 的专用安装目录";
                dialog.SelectedPath = folder.Text;
                if (dialog.ShowDialog(new Owner(window)) == Forms.DialogResult.OK) folder.Text = dialog.SelectedPath;
            }
        };
        window.MouseLeftButtonDown += delegate(object sender, MouseButtonEventArgs e)
        {
            if (!e.Handled && e.LeftButton == MouseButtonState.Pressed && window.IsMouseOver)
                window.DragMove();
        };
        window.PreviewKeyDown += delegate(object sender, KeyEventArgs e)
        {
            if (e.Key == Key.Escape && worker == null) { e.Handled = true; window.Close(); }
        };
        window.Closing += delegate(object sender, CancelEventArgs e) { if (worker != null) e.Cancel = true; };
        timer.Interval = TimeSpan.FromMilliseconds(40);
        timer.Tick += delegate { Poll(); };
    }

    private sealed class Owner : Forms.IWin32Window
    {
        public IntPtr Handle { get; private set; }
        public Owner(Window window) { Handle = new System.Windows.Interop.WindowInteropHelper(window).Handle; }
    }

    private void Expand(bool open)
    {
        options.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        toggle.Content = open ? "⌃  自定义选项" : "⌄  自定义选项";
    }

    private void BeginInstall()
    {
        try
        {
            string entered = folder.Text.Trim();
            if (!Path.IsPathRooted(entered) || entered.IndexOfAny(Path.GetInvalidPathChars()) >= 0)
                throw new ArgumentException("请选择完整的安装目录。");
            string path = Path.GetFullPath(entered).TrimEnd('\\');
            if (!Path.IsPathRooted(path) || path.Length <= Path.GetPathRoot(entered).Length || File.Exists(path))
                throw new ArgumentException("请选择应用专用文件夹。");
            folder.Text = path;
            string name = @"Local\JinoInstall-" + Guid.NewGuid().ToString("N");
            progress = new Semaphore(0, 100, name);
            ProcessStartInfo info = new ProcessStartInfo(installer, "/S /D=" + path);
            info.UseShellExecute = false;
            info.EnvironmentVariables["JINO_INSTALL_PROGRESS"] = name;
            info.EnvironmentVariables["JINO_INSTALL_STARTUP"] = startup.IsChecked == true ? "1" : "0";
            worker = Process.Start(info);
            options.Visibility = toggle.Visibility = install.Visibility = dismiss.Visibility = Visibility.Collapsed;
            progressArea.Visibility = Visibility.Visible;
            percent = 0;
            ShowProgress();
            timer.Start();
        }
        catch (Exception ex)
        {
            if (progress != null) { progress.Dispose(); progress = null; }
            MessageBox.Show(window, ex.Message, "无法开始安装", MessageBoxButton.OK, MessageBoxImage.Information);
        }
    }

    private void ShowProgress()
    {
        fill.Width = 320.0 * percent / 100;
        runner.Margin = new Thickness(fill.Width, 0, 0, 0);
        status.Text = percent == 0 ? "正在准备安装…" : "已安装 " + percent + "%";
    }

    private void Poll()
    {
        int previous = percent;
        while (progress.WaitOne(0)) percent++;
        if (percent != previous) ShowProgress();
        if (!worker.HasExited) return;
        timer.Stop();
        int code = worker.ExitCode;
        worker.Dispose();
        worker = null;
        progress.Dispose();
        progress = null;
        progressArea.Visibility = Visibility.Collapsed;
        install.Visibility = dismiss.Visibility = Visibility.Visible;
        if (code == 0)
        {
            finished = true;
            result = 0;
            install.Content = "打开 Jino";
            Control<TextBlock>("Completed").Visibility = Visibility.Visible;
            install.Focus();
            return;
        }
        toggle.Visibility = Visibility.Visible;
        Expand(true);
        string reason = code == 2 ? "所选文件夹已有其他文件，请选择新的专用文件夹。" :
            code == 3 ? "请先从托盘退出正在运行的 Jino，再重试。" :
            "请检查剩余空间和目录写入权限，再重试。错误码 " + code;
        MessageBox.Show(window, reason, "安装未完成", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    private void Launch()
    {
        try
        {
            string exe = Path.Combine(folder.Text, "Jino的小岛.exe");
            Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = folder.Text });
            window.Close();
        }
        catch (Exception ex) { MessageBox.Show(window, ex.Message, "无法打开 Jino"); }
    }
}

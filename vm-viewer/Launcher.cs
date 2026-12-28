// Windows 11 launcher. No shell expansion, no elevations, no external links.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;
using System.Reflection;

[assembly: AssemblyTitle("DeskPet OS 1.0 · 가상 머신")]
[assembly: AssemblyProduct("DeskPet OS 1.0")]
[assembly: AssemblyVersion("1.0.1.0")]
[assembly: AssemblyFileVersion("1.0.1.0")]

internal sealed class VmLauncher : Form
{
    private static readonly string Folder = Path.GetDirectoryName(Application.ExecutablePath);
    private const string Product = "DeskPet OS 1.0";
    private readonly ProgressBar progress;
    private readonly Label stage;
    private readonly Label note;
    private readonly Button stop;
    private readonly Process vm;
    private bool cancelled, complete;
    private string error;

    [DllImport("user32.dll")]
    private static extern bool SetProcessDPIAware();

    [STAThread]
    private static int Main(string[] args)
    {
        bool test = args.Length > 0 && args[0] == "--check";
        try
        {
            if (args.Length > (test ? 2 : 1)) return 2;
            var image = args.Length > (test ? 1 : 0) ? args[args.Length-1] : null;
            if (image != null)
            {
                image = Path.GetFullPath(image);
                if (image.StartsWith(@"\\", StringComparison.Ordinal) || !File.Exists(image) ||
                    !(image.EndsWith(".img", StringComparison.OrdinalIgnoreCase) ||
                      image.EndsWith(".img.xz", StringComparison.OrdinalIgnoreCase)))
                    throw new ArgumentException("DeskPet OS 1.0의 로컬 .img.xz 또는 .img 파일을 선택하세요.");
            }
            if (!File.Exists(Path.Combine(Folder,"viewer.py")))
                throw new ArgumentException("실행 파일과 vm-viewer의 나머지 파일을 한 폴더에 두세요.");
            if (test)
            {
                using (var check=CreateProcess(image,true))
                {
                    check.Start();
                    check.WaitForExit();
                    return check.ExitCode;
                }
            }
            SetProcessDPIAware();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var launcher=new VmLauncher(image))
            {
                Application.Run(launcher);
                return launcher.error == null ? 0 : 1;
            }
        }
        catch (Exception e)
        {
            if (!test) MessageBox.Show(e is ArgumentException ? e.Message :
                "WSL 2와 Ubuntu 24.04, 배포 파일을 확인하세요.", Product, MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return 1;
        }
    }

    private static Process CreateProcess(string image,bool check)
    {
        // Pass the current directory as a Windows path to WSL. No user-supplied shell code.
        var args = "--distribution Ubuntu --cd \""+Folder+"\" --exec /usr/bin/python3 -I -S -B -u ./viewer.py"
            + (check ? " --check" : " --pipe")
            + (image == null ? "" : " --image \"" + image + "\"");
        var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"wsl.exe"),args);
        start.WorkingDirectory = Folder;
        start.UseShellExecute = false;
        start.CreateNoWindow = true;
        if (!check)
        {
            start.RedirectStandardInput = true;
            start.RedirectStandardOutput = true;
            start.RedirectStandardError = true;
            start.StandardOutputEncoding = Encoding.UTF8;
            start.StandardErrorEncoding = Encoding.UTF8;
        }
        return new Process { StartInfo=start };
    }

    private Label Copy(string title,int x,int y,int width,int height,float size,Color ink,bool bold)
    {
        var line=new Label();
        line.Text=title;
        line.SetBounds(x,y,width,height);
        line.Font=new Font("맑은 고딕",size,bold ? FontStyle.Bold : FontStyle.Regular,GraphicsUnit.Point);
        line.AutoEllipsis=true;
        line.UseMnemonic=false;
        line.ForeColor=ink;
        line.TextAlign=ContentAlignment.MiddleLeft;
        Controls.Add(line);
        return line;
    }

    internal VmLauncher(string image)
    {
        AutoScaleDimensions = new SizeF(96F,96F);
        AutoScaleMode = AutoScaleMode.Dpi;
        Text = Product + "  ·  가상 머신";
        StartPosition=FormStartPosition.CenterScreen;
        FormBorderStyle=FormBorderStyle.FixedSingle;
        MaximizeBox=false;
        BackColor=Color.FromArgb(249,251,251);
        ClientSize=new Size(536,244);
        Font=new Font("맑은 고딕",10f);
        Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        var logo=new PictureBox();
        logo.SetBounds(26,23,54,54);
        // ICO entries use PNG payloads. Draw the decoded Win32 handle, not a BMP frame.
        using (var resources=Assembly.GetExecutingAssembly().GetManifestResourceStream("momo.ico"))
        using (var face=new Icon(resources,new Size(64,64)))
        using (var handle=Icon.FromHandle(face.Handle))
            logo.Image=handle.ToBitmap();
        logo.SizeMode=PictureBoxSizeMode.Zoom;
        Controls.Add(logo);
        var fg=Color.FromArgb(19,36,36);
        var hint=Color.FromArgb(69,88,88);
        Copy(Product,94,18,405,35,17,fg,true);
        Copy("Rust 1.0.1   ·   오프라인 가상 머신   ·   ARM64   ·   800 × 480",95,51,429,27,9.5f,hint,false);
        stage=Copy("Ubuntu와 연결하고 있습니다.",24,95,484,35,11,fg,false);
        progress=new ProgressBar();
        progress.SetBounds(28,140,480,9);
        progress.Style=ProgressBarStyle.Continuous;
        Controls.Add(progress);
        note=Copy("종료하면 가상 환경에서 바꾼 내용이 사라집니다.",24,181,376,42,10,hint,false);
        stop=new Button();
        stop.Text="취소";
        stop.FlatStyle=FlatStyle.System;
        stop.SetBounds(402,183,107,36);
        stop.Click+=delegate { Close(); };
        Controls.Add(stop);
        CancelButton=stop;
        vm=CreateProcess(image,false);
        Shown+=delegate { Start(); };
    }

    private void Start()
    {
        try
        {
            vm.OutputDataReceived+=delegate(object sender,DataReceivedEventArgs e)
            {
                if (e.Data!=null && e.Data.StartsWith("MOMO ",StringComparison.Ordinal))
                    Post(delegate { UpdateStatus(e.Data); });
            };
            // The guest sends only safe translated status messages. Raw system errors stay private.
            vm.ErrorDataReceived+=delegate { };
            vm.Start();
            vm.BeginOutputReadLine();
            vm.BeginErrorReadLine();
            // WaitForExit also drains the final status line from the redirected streams.
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                try
                {
                    vm.WaitForExit();
                    int code=vm.ExitCode;
                    Post(delegate { Finish(code); });
                }
                catch (InvalidOperationException) { Post(delegate { Finish(1); }); }
            });
        }
        catch { Finish(1); }
    }

    private void Post(Action action)
    {
        if (IsDisposed || !IsHandleCreated) return;
        try { BeginInvoke(action); }
        catch (InvalidOperationException) { }
    }

    private void UpdateStatus(string line)
    {
        if (cancelled || complete) return;
        var fields=line.Split(new[] {' '},3);
        int n;
        if (fields.Length!=3 || !Int32.TryParse(fields[1],out n)) return;
        if (n<0) error=fields[2];
        else progress.Value=Math.Min(100,n);
        stage.Text=fields[2];
        if (n==100) Hide();
    }

    private void Finish(int result)
    {
        if (complete) return;
        complete=true;
        if (cancelled || result==0)
        {
            Close();
            return;
        }
        error=error ?? "WSL 2의 Ubuntu 24.04와 WSLg를 확인하세요.";
        Show();
        progress.Visible=false;
        stage.Height=note.Top-stage.Top;
        stage.AutoEllipsis=false;
        stage.Text=error;
        stage.ForeColor=Color.FromArgb(152,36,35);
        note.Text="자세한 오류는 같은 폴더의 .cmd 파일로 확인하세요.";
        stop.Text="닫기";
        stop.Enabled=true;
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (!complete && e.CloseReason==CloseReason.UserClosing)
        {
            e.Cancel=true;
            if (!cancelled)
            {
                cancelled=true;
                stage.Text="임시 가상 머신을 정리하고 있습니다.";
                stop.Enabled=false;
                try
                {
                    var input=vm.StandardInput.BaseStream;
                    input.WriteByte(10);
                    input.Flush();
                    input.Close();
                }
                catch (IOException) { }
                catch (InvalidOperationException) { }
            }
        }
        base.OnFormClosing(e);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing && vm!=null) vm.Dispose();
        base.Dispose(disposing);
    }
}

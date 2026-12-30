// Windows 11 launcher. No shell expansion, no elevations, no external links.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Globalization;

[assembly: AssemblyTitle("DeskPet OS 1.0 · 가상 머신")]
[assembly: AssemblyProduct("DeskPet OS 1.0")]
[assembly: AssemblyVersion("1.0.4.0")]
[assembly: AssemblyFileVersion("1.0.4.0")]

internal sealed class VmLauncher : Form
{
    private static readonly string Folder = Path.GetDirectoryName(Application.ExecutablePath);
    private const string Product = "DeskPet OS 1.0";
    private readonly ProgressBar progress;
    private readonly Label stage;
    private readonly Label note;
    private readonly Button stop;
    private readonly Button start;
    private readonly ComboBox resolution;
    private readonly CheckBox fullscreen;
    private readonly Label summary;
    private readonly string source;
    private Process vm;
    private bool cancelled, complete;
    private string error;

    [DllImport("user32.dll")]
    private static extern bool SetProcessDPIAware();

    [STAThread]
    private static int Main(string[] args)
    {
        bool test = Array.IndexOf(args,"--check") >= 0;
        try
        {
            string image=null;
            string mode=null;
            bool full=false;
            for (int i=0;i<args.Length;i++)
            {
                if (args[i]=="--check") continue;
                if (args[i]=="--fullscreen") { full=true; continue; }
                if ((args[i]=="--resolution" || args[i]=="--mode") && i+1<args.Length && mode==null)
                {
                    mode=CheckMode(args[++i]);
                    if (mode==null) throw new ArgumentException("해상도 값을 확인하세요. 입력 예시는 1280x720입니다.");
                    continue;
                }
                if (image!=null || args[i].StartsWith("--",StringComparison.Ordinal)) return 2;
                image=args[i];
            }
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
                using (var check=CreateProcess(image,true,mode??"800x480",false))
                {
                    check.Start();
                    check.WaitForExit();
                    return check.ExitCode;
                }
            }
            SetProcessDPIAware();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var launcher=new VmLauncher(image,mode,full))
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

    internal static string CheckMode(string text)
    {
        if (text==null || text.Length>28) return null;
        var match=Regex.Match(text.Trim(),@"\A([1-9][0-9]{2,3})[ ]*[xX×][ ]*([1-9][0-9]{2,3})\z");
        if (!match.Success) return null;
        int w=Int32.Parse(match.Groups[1].Value,CultureInfo.InvariantCulture);
        int h=Int32.Parse(match.Groups[2].Value,CultureInfo.InvariantCulture);
        if (w<320 || w>5120 || h<240 || h>5120 || w*h>4096*2160) return null;
        return w.ToString(CultureInfo.InvariantCulture)+"x"+h.ToString(CultureInfo.InvariantCulture);
    }

    private static Process CreateProcess(string image,bool check,string mode,bool full)
    {
        // Pass the current directory as a Windows path to WSL. No user-supplied shell code.
        string safeMode=CheckMode(mode);
        if (safeMode==null) throw new ArgumentException("해상도 값을 확인하세요.");
        var args = "--distribution Ubuntu --cd \""+Folder+"\" --exec /usr/bin/python3 -I -S -B -u ./viewer.py"
            + (check ? " --check" : " --pipe")
            + " --resolution "+safeMode
            + (full && !check ? " --fullscreen" : "")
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

    internal VmLauncher(string image,string selectedMode=null,bool full=false)
    {
        source=image;
        AutoScaleDimensions = new SizeF(96F,96F);
        AutoScaleMode = AutoScaleMode.Dpi;
        Text = Product + "  ·  가상 머신";
        StartPosition=FormStartPosition.CenterScreen;
        FormBorderStyle=FormBorderStyle.FixedSingle;
        MaximizeBox=false;
        BackColor=Color.FromArgb(249,251,251);
        ClientSize=new Size(552,324);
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
        Copy("Rust 1.0.4   ·   OpenBot 내장   ·   ARM64 가상 머신",95,51,426,27,9.5f,hint,false);
        stage=Copy("가상 화면 해상도",24,92,496,34,11,fg,true);
        resolution=new ComboBox();
        resolution.Name="resolution";
        resolution.AccessibleName="가상 화면 해상도";
        resolution.DropDownStyle=ComboBoxStyle.DropDown;
        resolution.MaxLength=28;
        resolution.Font=new Font("Segoe UI",12f);
        resolution.SetBounds(28,131,314,38);
        resolution.Items.AddRange(new object[]{"800 × 480","800 × 600","1024 × 600","1024 × 768",
            "1280 × 720","1280 × 800","1280 × 1024","1366 × 768","1600 × 900","1920 × 1080",
            "1920 × 1200","2560 × 1080","2560 × 1440","3440 × 1440","3840 × 2160",
            "3840 × 1080","5120 × 1440","1440 × 5120",
            "480 × 800","720 × 1280"});
        resolution.SelectedIndex=0;
        if (selectedMode!=null) resolution.Text=selectedMode.Replace("x"," × ");
        Controls.Add(resolution);
        fullscreen=new CheckBox();
        fullscreen.Text="전체 화면으로 열기";
        fullscreen.FlatStyle=FlatStyle.System;
        fullscreen.SetBounds(367,130,169,34);
        fullscreen.Checked=full;
        Controls.Add(fullscreen);
        summary=Copy("",24,174,502,62,9.5f,hint,false);
        progress=new ProgressBar();
        progress.SetBounds(28,143,496,10);
        progress.Style=ProgressBarStyle.Continuous;
        progress.Visible=false;
        Controls.Add(progress);
        note=Copy("창을 닫으면 임시 데이터가 사라집니다.",24,249,283,55,9.5f,hint,false);
        stop=new Button();
        stop.Text="취소";
        stop.FlatStyle=FlatStyle.System;
        stop.SetBounds(307,257,99,40);
        stop.Click+=delegate { Close(); };
        Controls.Add(stop);
        CancelButton=stop;
        start=new Button();
        start.Name="launch";
        start.Text="시작";
        start.Font=new Font("맑은 고딕",10f,FontStyle.Bold);
        start.FlatStyle=FlatStyle.Flat;
        start.BackColor=Color.FromArgb(15,99,205);
        start.ForeColor=Color.White;
        start.FlatAppearance.BorderSize=0;
        start.SetBounds(416,257,108,40);
        start.Click+=delegate { Start(); };
        Controls.Add(start);
        AcceptButton=start;
        resolution.TextChanged+=delegate { DescribeMode(); };
        DescribeMode();
        if (selectedMode!=null) Shown+=delegate { Start(); };
    }

    // Use the same raster families as deskpet_system::aspect_ratio.
    internal static string Aspect(int w,int h)
    {
        int x=Math.Max(w,h), y=Math.Min(w,h);
        int a=x, b=y;
        while (b!=0) { int remainder=a%b; a=b; b=remainder; }
        x/=a;
        y/=a;
        if (x==8 && y==5) { x=16; y=10; }
        else if ((x==7 && y==3) || (x==64 && y==27) || (x==43 && y==18) || (x==12 && y==5))
            { x=21; y=9; }
        else if ((x==683 && y==384) || (x==85 && y==48) || (x==427 && y==240) || (x==853 && y==480))
            { x=16; y=9; }
        return w<h ? y+":"+x : x+":"+y;
    }

    private static int Span(int output,int basis,int cap,float scale)
    {
        float margin=Math.Max(0f,(output-basis*scale)*.5f);
        int more=Math.Min(cap,(int)Math.Floor(margin/scale+.0001f));
        int start=(int)Math.Round(margin-more*scale,MidpointRounding.AwayFromZero);
        int end=(int)Math.Round(margin+(basis+more)*scale,MidpointRounding.AwayFromZero);
        return Math.Min(output,end)-Math.Max(0,start);
    }

    internal static string Summary(int w,int h)
    {
        float scale=Math.Min(w/800f,h/480f);
        string info=String.Format("화면 비율  {0}   ·   최대 창 영역  {1} × {2}",
            Aspect(w,h),Span(w,800,180,scale),Span(h,480,476,scale));
        return info+"\r\n"+(h>=w ? "세로·정사각 화면에서는 설정과 수첩 탭이 아래에 나타납니다."
            : "목록에서 선택하거나 원하는 가로와 세로를 직접 입력하세요.");
    }

    private void DescribeMode()
    {
        var mode=CheckMode(resolution.Text);
        start.Enabled=mode!=null;
        start.BackColor=mode==null ? Color.FromArgb(220,227,232) : Color.FromArgb(15,99,205);
        summary.ForeColor=mode==null ? Color.FromArgb(161,53,41) : Color.FromArgb(69,88,88);
        if (mode==null)
        {
            summary.Text="예시 1280x720  ·  가로 320~5120, 세로 240~5120\r\n전체 크기는 8,847,360픽셀을 넘을 수 없습니다.";
            return;
        }
        string[] numbers=mode.Split('x');
        int w=Int32.Parse(numbers[0],CultureInfo.InvariantCulture), h=Int32.Parse(numbers[1],CultureInfo.InvariantCulture);
        summary.Text=Summary(w,h);
    }

    private void Start()
    {
        if (vm!=null || complete || cancelled) return;
        var mode=CheckMode(resolution.Text);
        if (mode==null) return;
        try
        {
            AcceptButton=null;
            start.Visible=false;
            resolution.Visible=false;
            fullscreen.Visible=false;
            progress.Visible=true;
            stage.Text="Ubuntu와 연결하고 있습니다.";
            summary.Text="가상 화면  "+mode.Replace("x"," × ")+"\r\n모모가 준비되면 이 창은 자동으로 닫힙니다.";
            vm=CreateProcess(source,false,mode,fullscreen.Checked);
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
        summary.Visible=false;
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
        if (vm!=null && !complete && e.CloseReason==CloseReason.UserClosing)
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

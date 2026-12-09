param(
    [Parameter(Mandatory = $true)]
    [string] $StatePath,

    [ValidateSet('owned', 'wpf')]
    [string] $PopupMode = 'owned'
)

$ErrorActionPreference = 'Stop'
$wpf = @('WindowsBase', 'PresentationCore', 'PresentationFramework', 'System.Xaml')
$references = @($wpf | ForEach-Object { [Reflection.Assembly]::LoadWithPartialName($_).Location })

Add-Type -ReferencedAssemblies $references -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

public sealed class MuseLinkPhaseOneFixture
{
    public const string WindowTitle = "MuseLink Computer Use Fixture";

    [DllImport("user32.dll")]
    private static extern bool SetWindowPos(IntPtr window, IntPtr insertAfter,
        int x, int y, int width, int height, uint flags);

    [DllImport("user32.dll")]
    private static extern int GetWindowLong(IntPtr window, int index);

    [DllImport("user32.dll")]
    private static extern int SetWindowLong(IntPtr window, int index, int value);

    private readonly string statePath;
    private readonly string popupMode;
    private Case target;
    private Case cover;
    private int generation = 1;

    private sealed class Case
    {
        public Window Window;
        public TextBox Input;
        public CheckBox First;
        public CheckBox Second;
        public Window OwnedPopup;
        public IntPtr PopupHandle;
        public bool PopupOpen;
        public bool OptionSelected;
        public int Submissions;
        public int Exports;
        public Button Export;
    }

    private MuseLinkPhaseOneFixture(string statePath, string popupMode)
    {
        this.statePath = statePath;
        this.popupMode = popupMode;
    }

    public static void Run(string statePath, string popupMode)
    {
        var application = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        var fixture = new MuseLinkPhaseOneFixture(statePath, popupMode);
        application.Startup += (sender, args) => fixture.Open();
        application.Run();
    }

    private void Open()
    {
        target = MakeCase();
        cover = MakeCase();
        ArrangeWindows();
        WriteState();
        var signals = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(100) };
        signals.Tick += (sender, args) =>
        {
            if (File.Exists(statePath + ".hang") && !File.Exists(statePath + ".hung"))
            {
                File.WriteAllText(statePath + ".hung", "hung");
                System.Threading.Thread.Sleep(20000);
            }
            if (File.Exists(statePath + ".disable-export"))
            {
                if (target.Export.IsEnabled)
                {
                    target.Export.IsEnabled = false;
                    WriteState();
                }
            }
            if (File.Exists(statePath + ".recreate") && generation == 1)
            {
                RecreateTarget();
            }
        };
        signals.Start();
    }

    private void ArrangeWindows()
    {
        const uint preserveGeometryAndFocus = 0x0001 | 0x0002 | 0x0010;
        SetWindowPos(Handle(cover), IntPtr.Zero, 0, 0, 0, 0, preserveGeometryAndFocus);
    }

    private Case MakeCase()
    {
        var window = new Window
        {
            Title = WindowTitle,
            Width = 365,
            Height = 320,
            Left = SystemParameters.WorkArea.Right - 385,
            Top = SystemParameters.WorkArea.Bottom - 340,
            ShowActivated = false
        };
        var current = new Case { Window = window };
        var stack = new StackPanel { Margin = new Thickness(12) };
        window.Content = stack;

        current.Input = new TextBox();
        AutomationProperties.SetName(current.Input, "Fixture input");
        AutomationProperties.SetAutomationId(current.Input, "fixture-input");
        current.Input.TextChanged += (sender, args) => WriteState();
        stack.Children.Add(current.Input);

        current.First = AddRow(stack, "First row");
        current.Second = AddRow(stack, "Second row");

        var open = new Button { Content = "Show choices" };
        var choose = new Button { Content = "Select option" };
        stack.Children.Add(open);
        if (popupMode == "wpf")
        {
            AddWpfPopup(stack, current, open, choose);
        }
        else
        {
            open.Click += (sender, args) => ShowOwnedPopup(current, choose);
            choose.Click += (sender, args) =>
            {
                current.OptionSelected = true;
                current.OwnedPopup.Close();
            };
        }

        var submit = new Button { Content = "Submit fixture" };
        submit.Click += (sender, args) =>
        {
            if (current.Input.Text == "muse-qa-value" && current.First.IsChecked == true
                && current.Second.IsChecked == false && current.OptionSelected)
            {
                current.Submissions++;
                WriteState();
            }
        };
        stack.Children.Add(submit);

        var replace = new Button { Content = "Recreate fixture window" };
        replace.Click += (sender, args) =>
        {
            if (current == target)
            {
                current.Window.Dispatcher.BeginInvoke(new Action(RecreateTarget));
            }
        };
        stack.Children.Add(replace);

        current.Export = new Button { Content = "Export fixture" };
        var exportStatus = new TextBlock { Text = "Exported: 0" };
        current.Export.Click += (sender, args) =>
        {
            File.AppendAllText(statePath + "." + Handle(current).ToInt64() + ".export",
                "fixture-export" + Environment.NewLine);
            current.Exports++;
            exportStatus.Text = "Exported: " + current.Exports;
            WriteState();
        };
        stack.Children.Add(current.Export);
        stack.Children.Add(exportStatus);

        window.Show();
        return current;
    }

    private void AddWpfPopup(StackPanel stack, Case current, Button open, Button choose)
    {
        var popup = new Popup
        {
            PlacementTarget = open,
            Placement = PlacementMode.Bottom,
            StaysOpen = true,
            Child = choose
        };
        popup.Opened += (sender, args) =>
        {
            var source = PresentationSource.FromVisual(choose) as HwndSource;
            RecordPopup(current, source == null ? IntPtr.Zero : source.Handle, true);
        };
        popup.Closed += (sender, args) => RecordPopup(current, IntPtr.Zero, false);
        open.Click += (sender, args) => popup.IsOpen = true;
        choose.Click += (sender, args) =>
        {
            current.OptionSelected = true;
            popup.IsOpen = false;
        };
        stack.Children.Add(popup);
    }

    private void ShowOwnedPopup(Case current, Button choose)
    {
        var popup = new Window
        {
            Owner = current.Window,
            Title = "Fixture choices",
            Content = choose,
            Left = current.Window.Left + 30,
            Top = current.Window.Top + 80,
            Width = 180,
            Height = 80,
            ShowActivated = false,
            ShowInTaskbar = false,
            ResizeMode = ResizeMode.NoResize,
            WindowStyle = WindowStyle.None
        };
        current.OwnedPopup = popup;
        popup.Closed += (sender, args) =>
        {
            popup.Content = null;
            current.OwnedPopup = null;
            RecordPopup(current, IntPtr.Zero, false);
        };
        IntPtr handle = new WindowInteropHelper(popup).EnsureHandle();
        const int windowStyle = -16;
        const int extendedStyle = -20;
        const int popupStyle = unchecked((int)0x80000000);
        const int toolWindow = 0x80;
        SetWindowLong(handle, windowStyle, GetWindowLong(handle, windowStyle) | popupStyle);
        SetWindowLong(handle, extendedStyle, GetWindowLong(handle, extendedStyle) | toolWindow);
        popup.Show();
        RecordPopup(current, handle, true);
    }

    private void RecordPopup(Case current, IntPtr handle, bool open)
    {
        current.PopupHandle = handle;
        current.PopupOpen = open;
        WriteState();
    }

    private CheckBox AddRow(StackPanel stack, string name)
    {
        var row = new GroupBox { Header = name };
        AutomationProperties.SetName(row, name);
        var control = new CheckBox { Content = "Include" };
        AutomationProperties.SetAutomationId(control, "repeat-include");
        control.Checked += (sender, args) => WriteState();
        control.Unchecked += (sender, args) => WriteState();
        row.Content = control;
        stack.Children.Add(row);
        return control;
    }

    private void RecreateTarget()
    {
        target.Window.Close();
        generation++;
        target = MakeCase();
        ArrangeWindows();
        WriteState();
    }

    private static IntPtr Handle(Case current)
    {
        return new WindowInteropHelper(current.Window).Handle;
    }

    private static string State(Case current)
    {
        return String.Format(
            @"{{""handle"":{0},""inputSet"":{1},""first"":{2},""second"":{3},""option"":{4},""submissions"":{5},""popupOpen"":{6},""popupHandle"":{7},""exportEnabled"":{8}}}",
            Handle(current).ToInt64(), Flag(current.Input.Text == "muse-qa-value"),
            Flag(current.First.IsChecked == true), Flag(current.Second.IsChecked == true),
            Flag(current.OptionSelected), current.Submissions, Flag(current.PopupOpen),
            current.PopupHandle.ToInt64(), Flag(current.Export.IsEnabled));
    }

    private static string Flag(bool value)
    {
        return value ? "true" : "false";
    }

    private void WriteState()
    {
        if (target == null || cover == null)
        {
            return;
        }

        File.WriteAllText(statePath, String.Format(
            @"{{""generation"":{0},""target"":{1},""cover"":{2}}}",
            generation, State(target), State(cover)));
    }
}
"@

[MuseLinkPhaseOneFixture]::Run($StatePath, $PopupMode)

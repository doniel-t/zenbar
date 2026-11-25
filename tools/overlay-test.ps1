<#
  overlay-test.ps1 â€” does caelum receive taskbar overlay badges?

  Creates a test window and drives ITaskbarList3 exactly like apps do
  (SetOverlayIcon with a description, progress), then removes the badge.
  Run caelum with CAELUM_DEBUG=1 and stderr redirected, then check its log
  for "taskband:" lines.
#>
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface ITaskbarList3 {
    void HrInit();
    void AddTab(IntPtr hwnd);
    void DeleteTab(IntPtr hwnd);
    void ActivateTab(IntPtr hwnd);
    void SetActiveAlt(IntPtr hwnd);
    void MarkFullscreenWindow(IntPtr hwnd, [MarshalAs(UnmanagedType.Bool)] bool full);
    void SetProgressValue(IntPtr hwnd, ulong done, ulong total);
    void SetProgressState(IntPtr hwnd, int flags);
    void RegisterTab(IntPtr tab, IntPtr main);
    void UnregisterTab(IntPtr tab);
    void SetTabOrder(IntPtr tab, IntPtr before);
    void SetTabActive(IntPtr tab, IntPtr main, uint reserved);
    void ThumbBarAddButtons(IntPtr hwnd, uint count, IntPtr buttons);
    void ThumbBarUpdateButtons(IntPtr hwnd, uint count, IntPtr buttons);
    void ThumbBarSetImageList(IntPtr hwnd, IntPtr himl);
    void SetOverlayIcon(IntPtr hwnd, IntPtr hIcon, [MarshalAs(UnmanagedType.LPWStr)] string description);
}

public static class TaskbarTest {
    static ITaskbarList3 t;
    public static void Init() {
        t = (ITaskbarList3)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("56FDF344-FD6D-11d0-958A-006097C9A090")));
        t.HrInit();
    }
    public static void Overlay(IntPtr hwnd, IntPtr icon, string desc) { t.SetOverlayIcon(hwnd, icon, desc); }
    public static void Progress(IntPtr hwnd, int state, ulong done) { t.SetProgressState(hwnd, state); t.SetProgressValue(hwnd, done, 100); }
}
'@

$form = New-Object System.Windows.Forms.Form
$form.Text = "caelum overlay test"
$form.ShowInTaskbar = $true
$form.StartPosition = 'Manual'
$form.Location = New-Object System.Drawing.Point(-30000, -30000)
$form.Show()
# a hidden launching process (-WindowStyle Hidden) would hide the first window: force it visible
Add-Type -Name SW -Namespace W -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int n);'
[W.SW]::ShowWindowAsync($form.Handle, 4) | Out-Null
[System.Windows.Forms.Application]::DoEvents()
"test window: 0x{0:X}" -f $form.Handle.ToInt64()

[TaskbarTest]::Init()
Start-Sleep -Milliseconds 500
[TaskbarTest]::Overlay($form.Handle, [System.Drawing.SystemIcons]::Error.Handle, "3 test messages")
"overlay set"
[TaskbarTest]::Progress($form.Handle, 2, 40)   # TBPF_NORMAL, 40%
Start-Sleep -Seconds 3
[TaskbarTest]::Overlay($form.Handle, [IntPtr]::Zero, $null)
"overlay removed"
Start-Sleep -Milliseconds 500
$form.Close()


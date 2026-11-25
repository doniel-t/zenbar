<#
  badge-diag.ps1 — what taskbar badge information is readable on this Windows 11 install?

  Tests, in order:
    1. UI Automation on Shell_TrayWnd / Shell_SecondaryTrayWnd (all properties of every element)
    2. UserNotificationListener access from an unpackaged desktop process
    3. Visual: screenshots of each taskbar button's bounding rectangle

  Run with the normal Windows taskbar VISIBLE (stop caelum first):
    powershell -ExecutionPolicy Bypass -File tools\badge-diag.ps1 -Out C:\temp\badge-diag
#>
param([string]$Out = "$env:TEMP\badge-diag")

New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Collections.Generic;
public class BD {
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string w);
  [DllImport("user32.dll")] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string w);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
}
'@
[BD]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null
$A = [System.Windows.Automation.AutomationElement]
$report = New-Object System.Collections.Generic.List[string]
function Log($s) { $report.Add($s); $s }

# ------------------------------------------------------------------ 1. UIA
$bars = @()
$main = [BD]::FindWindow("Shell_TrayWnd", $null)
if ($main -ne [IntPtr]::Zero) { $bars += $main }
$after = [IntPtr]::Zero
while ($true) {
  $h = [BD]::FindWindowEx([IntPtr]::Zero, $after, "Shell_SecondaryTrayWnd", $null)
  if ($h -eq [IntPtr]::Zero -or $bars -contains $h) { break }
  $bars += $h; $after = $h
}
Log "== 1. UI Automation =="
$buttons = @()
foreach ($bar in $bars) {
  Log ("taskbar 0x{0:X} visible={1}" -f $bar.ToInt64(), [BD]::IsWindowVisible($bar))
  $root = $A::FromHandle($bar)
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  $stack = New-Object System.Collections.Stack
  $stack.Push(@($root, 0))
  $n = 0
  while ($stack.Count -gt 0 -and $n -lt 3000) {
    $pair = $stack.Pop(); $el = $pair[0]; $d = $pair[1]; $n++
    try {
      $c = $el.Current
      $full = try { $el.GetCurrentPropertyValue($A::FullDescriptionProperty) } catch { "" }
      $line = ("  " * [Math]::Min($d, 12)) + ("[{0}] name='{1}' aid='{2}' cls='{3}' help='{4}' status='{5}' desc='{6}' rect={7}" -f `
        $c.ControlType.ProgrammaticName, $c.Name, $c.AutomationId, $c.ClassName, $c.HelpText, $c.ItemStatus, $full, $c.BoundingRectangle)
      Log $line
      if ($c.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $c.Name -and -not $c.BoundingRectangle.IsEmpty) {
        $buttons += [pscustomobject]@{ Name = $c.Name; Rect = $c.BoundingRectangle; Aid = $c.AutomationId }
      }
    } catch {}
    $child = $walker.GetLastChild($el)
    while ($child -ne $null) { $stack.Push(@($child, $d + 1)); $child = $walker.GetPreviousSibling($child) }
  }
  Log "  ($n elements)"
}

# ------------------------------------------------------------------ 2. UserNotificationListener
Log ""
Log "== 2. UserNotificationListener =="
try {
  [Windows.UI.Notifications.Management.UserNotificationListener, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
  $l = [Windows.UI.Notifications.Management.UserNotificationListener]::Current
  Log ("access status: " + $l.GetAccessStatus())
} catch {
  Log ("unavailable: " + $_.Exception.Message)
}

# ------------------------------------------------------------------ 3. visual
Log ""
Log "== 3. Visual (button screenshots) =="
$i = 0
foreach ($b in $buttons) {
  $r = $b.Rect
  if ($r.Width -lt 8 -or $r.Height -lt 8 -or $r.Width -gt 600) { continue }
  $bmp = New-Object System.Drawing.Bitmap ([int]$r.Width), ([int]$r.Height)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen([int]$r.X, [int]$r.Y, 0, 0, $bmp.Size)
  $safe = ($b.Name -replace '[^\w\- ]', '_')
  if ($safe.Length -gt 40) { $safe = $safe.Substring(0, 40) }
  $file = Join-Path $Out ("btn{0:D2}_{1}.png" -f $i, $safe)
  $bmp.Save($file); $i++
  Log ("  {0}  ->  {1}" -f $b.Name, $file)
}
$report | Set-Content -Encoding utf8 (Join-Path $Out "report.txt")
"report: " + (Join-Path $Out "report.txt")

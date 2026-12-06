# Benchmarks de la release (espec. §6). Nunca toca el Discord real ni los datos del usuario:
# usa `--data-dir` temporal y `--pipe-prefix` propio, y sin Application ID no conecta.
#
#   powershell -ExecutionPolicy Bypass -File tools\bench\bench.ps1 [-Exe ruta] [-Runs 5]
#
# Sale con 1 si se supera un presupuesto obligatorio (la RAM con ventana es objetivo).

param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\presenceforge.exe'),
  [int]$Runs = 5
)
$ErrorActionPreference = 'Stop'

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class PfWin {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  // Ventana principal visible del proceso: la de título «PresenceForge» (la instancia
  // única crea otra ventana auxiliar que también cuenta como visible).
  public static IntPtr MainWindow(uint target) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint pid; GetWindowThreadProcessId(h, out pid);
      if (pid != target || !IsWindowVisible(h)) return true;
      var t = new StringBuilder(64); GetWindowText(h, t, 64);
      if (t.ToString() == "PresenceForge") { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
"@

$Exe = (Resolve-Path $Exe).Path
if (Get-Process presenceforge -ErrorAction SilentlyContinue) {
  Write-Error 'Hay una PresenceForge abierta. Ciérrala (también desde la bandeja) y repite.'
  exit 2
}

$data = Join-Path ([IO.Path]::GetTempPath()) ("pf-bench-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $data | Out-Null
$pipe = '\\.\pipe\pf-bench-' + $PID + '-'
$argv = @('--data-dir', "`"$data`"", '--pipe-prefix', $pipe)

function WebViews {
  @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" |
      Where-Object { $_.CommandLine -like "*$data*" } |
      ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue })
}
function Mb($bytes) { [math]::Round($bytes / 1MB, 1) }
# «Memoria» del Administrador de tareas: working set privado (RAM física no compartida).
function PrivateWs([int[]]$ids) {
  (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process |
      Where-Object { $ids -contains [int]$_.IDProcess } |
      Measure-Object WorkingSetPrivate -Sum).Sum
}

# Arranque: desde lanzar el proceso hasta que la ventana es visible. La ventana se crea
# invisible y solo se muestra cuando la UI ha pintado (`ui_ready`), así que equivale a
# «UI interactiva».
function Start-Measured {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process $Exe -ArgumentList $argv -PassThru
  while ($sw.ElapsedMilliseconds -lt 15000) {
    if ([PfWin]::MainWindow([uint32]$p.Id) -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 5
  }
  $sw.Stop()
  [pscustomobject]@{ Process = $p; Ms = $sw.ElapsedMilliseconds }
}

$times = @()
for ($i = 0; $i -lt $Runs; $i++) {
  $run = Start-Measured
  $times += $run.Ms
  if ($i -lt $Runs - 1) {
    Stop-Process -Id $run.Process.Id -Force
    $run.Process.WaitForExit()
    Start-Sleep -Milliseconds 800
  }
}
$app = $run.Process
$sorted = $times | Sort-Object
$median = $sorted[[int][math]::Floor($sorted.Count / 2)]

Start-Sleep 5
$app.Refresh()
$wv = WebViews
$ownWindow = $app.PrivateMemorySize64
$wvWindow = ($wv | Measure-Object PrivateMemorySize64 -Sum).Sum
$ramWindow = PrivateWs (@($app.Id) + @($wv | ForEach-Object { $_.Id }))

# Minimizada: WebView2 pasa a nivel de memoria bajo (D-057).
$main = [PfWin]::MainWindow([uint32]$app.Id)
[void][PfWin]::PostMessage($main, 0x0112, [IntPtr]0xF020, [IntPtr]::Zero) # WM_SYSCOMMAND, SC_MINIMIZE
Start-Sleep 10
$ramMin = PrivateWs (@($app.Id) + @(WebViews | ForEach-Object { $_.Id }))

[void][PfWin]::PostMessage($main, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
Start-Sleep 10
$app.Refresh()
$wvTray = (WebViews).Count
$ownTray = $app.PrivateMemorySize64
$ramTray = PrivateWs @($app.Id)
$cpu0 = $app.TotalProcessorTime
$sw = [Diagnostics.Stopwatch]::StartNew()
Start-Sleep 20
$app.Refresh()
$cpuPct = 100 * ($app.TotalProcessorTime - $cpu0).TotalMilliseconds / $sw.ElapsedMilliseconds / [Environment]::ProcessorCount
$alive = -not $app.HasExited

Stop-Process -Id $app.Id -Force
$app.WaitForExit()
Start-Sleep 1
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue

$size = (Get-Item $Exe).Length
$rows = @(
  [pscustomobject]@{ Medida = 'Tamaño del .exe'; Valor = "$(Mb $size) MB"; Presupuesto = '≤ 15 MB'; Ok = $size -le 15MB; Obligatorio = $true },
  [pscustomobject]@{ Medida = "Arranque hasta ventana visible (mediana de $Runs; $($times -join '/') ms)"; Valor = "$median ms"; Presupuesto = '≤ 1000 ms'; Ok = $median -le 1000; Obligatorio = $true },
  [pscustomobject]@{ Medida = "RAM con ventana (Administrador de tareas: exe + $($wv.Count) procesos WebView2)"; Valor = "$(Mb $ramWindow) MB (memoria comprometida $(Mb ($ownWindow + $wvWindow)) MB)"; Presupuesto = '≤ 120 MB (objetivo)'; Ok = $ramWindow -le 120MB; Obligatorio = $false },
  [pscustomobject]@{ Medida = 'RAM con la ventana minimizada'; Valor = "$(Mb $ramMin) MB"; Presupuesto = '≤ 60 MB (objetivo)'; Ok = $ramMin -le 60MB; Obligatorio = $false },
  [pscustomobject]@{ Medida = 'RAM en bandeja'; Valor = "$(Mb $ramTray) MB (comprometida $(Mb $ownTray) MB); procesos WebView2: $wvTray"; Presupuesto = '≤ 15 MB, 0 WebView2'; Ok = ($ownTray -le 15MB) -and ($wvTray -eq 0); Obligatorio = $true },
  [pscustomobject]@{ Medida = 'CPU en bandeja (20 s)'; Valor = ('{0:N2} %' -f $cpuPct); Presupuesto = '≈ 0 % (< 0,5 %)'; Ok = $cpuPct -lt 0.5 -and $alive; Obligatorio = $true }
)
$rows | Format-Table -AutoSize -Wrap | Out-String -Width 200 | Write-Output
$cpuName = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
$ram = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
$os = (Get-CimInstance Win32_OperatingSystem).Caption
Write-Output "Equipo: $cpuName · $ram GB · $os · $(Get-Date -Format 'yyyy-MM-dd HH:mm')"

if ($rows | Where-Object { $_.Obligatorio -and -not $_.Ok }) { exit 1 }
exit 0

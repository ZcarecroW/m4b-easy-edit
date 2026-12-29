<#
.SYNOPSIS
  Measures a fabula app's performance budget numbers on Windows: time to a visible window,
  memory of the whole process tree (app + WebView2 processes) and CPU while idle.

.DESCRIPTION
  Starts the release build -Runs times (the first run is reported separately as "cold"; Windows'
  file cache makes later runs "warm"). Per run: milliseconds until the app's first visible top-level
  window (fabula apps show the window only after the frontend mounted, so this is "first content"),
  then -SettleSeconds of quiet (WebView2 itself still works for a moment ~4 s after the start), then CPU time of the process tree over -IdleSeconds (in % of one
  core; counted in processor cycles, because Windows' own CPU times go in steps of 15.6 ms and miss short
  bursts: the same app came out between 0.26 and 1.3 %), private bytes and working set summed over the tree. Closes the app politely
  (WM_CLOSE), kills it after 5 s. Only windows of at least 200x150 px count: Tauri/tao create
  16x16 helper windows (single-instance, event target) that Windows reports as visible at once. Touches nothing else: no input, no screenshots.
  Run against a release build (`pnpm tauri build --no-bundle` or the installed app), never a
  debug build. The app gets an empty data folder of its own (FABULA_DATA_DIR, lib.rs), so nothing of
  the user's is read or started; no copy of it may be running. -Seed: a folder whose files are put into that data
  folder first (settings that skip a welcome dialog, for example).

  Last, one more start checks the rule "nobody looks = (almost) nothing": minimizes the window,
  waits until the interface is unloaded (the minutes shortened by environment variables), measures
  what is left and restores the window. -SkipUnload leaves it out.

.EXAMPLE
  pwsh -NoProfile -File scripts/perf-probe.ps1 -Exe "C:\Apps\Pixel Forge\src-tauri\target\release\pixel-forge.exe"
  pwsh -NoProfile -File scripts/perf-probe.ps1 -Exe C:\x\app.exe -Runs 5 -IdleSeconds 20 -Json C:\temp\perf.json
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [ValidateRange(1, 20)] [int] $Runs = 3,
  [ValidateRange(2, 120)] [int] $IdleSeconds = 8,
  [ValidateRange(0, 60)] [int] $SettleSeconds = 8,
  [switch] $SkipUnload,
  [string] $Seed,
  [string] $Json
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path $Exe)) { throw "Not found: $Exe" }
$name = [IO.Path]::GetFileNameWithoutExtension($Exe)
if (Get-Process -Name $name -ErrorAction SilentlyContinue) { throw "$name is already running - close it first." }
# An empty folder of its own: measuring must not start the queue, sync or watchers of the installed app.
$data = Join-Path ([IO.Path]::GetTempPath()) "fabula-perf-data-$PID"
$env:FABULA_DATA_DIR = $data
if ($Seed) { New-Item -ItemType Directory -Path $data -Force | Out-Null; Copy-Item -Path (Join-Path $Seed '*') -Destination $data -Recurse }
function Remove-Data {
  # WebView2 lets go of its files a moment after the app has ended
  for ($i = 0; $i -lt 20 -and (Test-Path -LiteralPath $data); $i++) {
    Remove-Item -LiteralPath $data -Recurse -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 250
  }
}
trap { Remove-Data; break }

# Right after a build the virus scanner still reads all the new files, and the first start takes a second longer
# (measured: 3.5 instead of 2.3 s). A program it has never seen costs 1.5 s once in any case.
$waiting = [Diagnostics.Stopwatch]::StartNew()
$calm = 0
while ($calm -lt 4 -and $waiting.Elapsed.TotalSeconds -lt 90) {
  $load = (Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average
  $calm = if ($load -lt 25) { $calm + 1 } else { 0 }
  Start-Sleep -Seconds 1
}

Add-Type -Namespace Fabula -Name Win -MemberDefinition @'
public delegate bool EnumProc(System.IntPtr hWnd, System.IntPtr lParam);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, System.IntPtr lParam);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr hWnd);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr hWnd, out uint pid);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool PostMessage(System.IntPtr hWnd, uint msg, System.IntPtr w, System.IntPtr l);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr hWnd, out RECT r);
// not ShowWindow: it waits for the app, and an app that hangs would hold this script, too
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool ShowWindowAsync(System.IntPtr hWnd, int cmd);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern System.IntPtr SendMessageTimeout(System.IntPtr hWnd, uint msg, System.IntPtr w, System.IntPtr l, uint flags, uint ms, out System.IntPtr result);
public static bool Responds(System.IntPtr hWnd) { System.IntPtr r; return SendMessageTimeout(hWnd, 0, System.IntPtr.Zero, System.IntPtr.Zero, 2, 3000, out r) != System.IntPtr.Zero; }
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsIconic(System.IntPtr hWnd);
public struct RECT { public int L, T, R, B; }
[System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern System.IntPtr OpenProcess(uint access, bool inherit, int id);
[System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern bool CloseHandle(System.IntPtr h);
[System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(System.IntPtr p, out ulong cycles);
public static double Cycles(int id) {
  System.IntPtr p = OpenProcess(0x1000, false, id); // PROCESS_QUERY_LIMITED_INFORMATION
  if (p == System.IntPtr.Zero) return 0;
  ulong cycles; QueryProcessCycleTime(p, out cycles); CloseHandle(p);
  return cycles;
}
[System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern bool GetProcessInformation(System.IntPtr p, int kind, ref THROTTLING t, int size);
struct THROTTLING { public uint Version, ControlMask, StateMask; }
// EcoQoS (ProcessPowerThrottling = 4, EXECUTION_SPEED = 1): Windows' efficiency mode, whatever a priority tool does
public static bool IsEconomical(System.IntPtr process) {
  THROTTLING t = new THROTTLING(); t.Version = 1;
  return GetProcessInformation(process, 4, ref t, 12) && (t.ControlMask & 1) == 1 && (t.StateMask & 1) == 1;
}
public static System.IntPtr VisibleWindowOf(uint pid) {
  System.IntPtr found = System.IntPtr.Zero;
  EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); RECT r; if (p == pid && IsWindowVisible(h) && GetWindowRect(h, out r) && r.R - r.L >= 200 && r.B - r.T >= 150) { found = h; return false; } return true; }, System.IntPtr.Zero);
  return found;
}
public static System.IntPtr MinimizedWindowOf(uint pid) {
  System.IntPtr found = System.IntPtr.Zero;
  EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h) && IsIconic(h)) { found = h; return false; } return true; }, System.IntPtr.Zero);
  return found;
}
'@

function Get-Tree([int] $rootId) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
  $ids = [System.Collections.Generic.HashSet[int]]::new(); [void]$ids.Add($rootId)
  do {
    $added = $false
    foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId) -and $ids.Add([int]$p.ProcessId)) { $added = $true } }
  } while ($added)
  $ids | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue }
}
# Cycles in a second of CPU time: counted on this process, busy for two seconds.
$self = Get-Process -Id $PID
$busy = [Diagnostics.Stopwatch]::StartNew(); $cycles = [Fabula.Win]::Cycles($PID); $self.Refresh(); $seconds = $self.TotalProcessorTime.TotalSeconds
while ($busy.ElapsedMilliseconds -lt 2000) { }
$cycles = [Fabula.Win]::Cycles($PID) - $cycles; $self.Refresh()
$perSecond = $cycles / ($self.TotalProcessorTime.TotalSeconds - $seconds)
function Get-CpuSeconds($procs) { ($procs | ForEach-Object { [Fabula.Win]::Cycles($_.Id) } | Measure-Object -Sum).Sum / $perSecond }

$results = @()
for ($run = 1; $run -le $Runs; $run++) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $proc = Start-Process -FilePath $Exe -PassThru
  $window = [IntPtr]::Zero
  while ($sw.Elapsed.TotalSeconds -lt 30) {
    $window = [Fabula.Win]::VisibleWindowOf([uint32]$proc.Id)
    if ($window -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 10
  }
  $startMs = [int]$sw.Elapsed.TotalMilliseconds
  if ($window -eq [IntPtr]::Zero) { Stop-Process -Id $proc.Id -Force; throw "No visible window after 30 s (run $run)" }

  Start-Sleep -Seconds $SettleSeconds
  $tree = @(Get-Tree $proc.Id)
  $cpu0 = Get-CpuSeconds $tree
  Start-Sleep -Seconds $IdleSeconds
  $tree = @(Get-Tree $proc.Id)
  $cpu1 = Get-CpuSeconds $tree
  $private = ($tree | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1MB
  $working = ($tree | Measure-Object -Property WorkingSet64 -Sum).Sum / 1MB

  $results += [pscustomobject]@{
    run           = $run
    startMs       = $startMs
    processes     = $tree.Count
    privateMB     = [math]::Round($private, 1)
    workingSetMB  = [math]::Round($working, 1)
    idleCpuPct    = [math]::Round(100 * ($cpu1 - $cpu0) / $IdleSeconds, 2)
  }

  [void][Fabula.Win]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
  if (-not $proc.WaitForExit(5000)) { Get-Tree $proc.Id | Stop-Process -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 2
}

function Wait-Until([scriptblock] $Condition, [int] $Seconds) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($sw.Elapsed.TotalSeconds -lt $Seconds) { if (& $Condition) { return $sw.Elapsed.TotalMilliseconds }; Start-Sleep -Milliseconds 20 }
  return $null
}

$unloaded = $null
if (-not $SkipUnload) {
  # 6 s: tools that boost the foreground program (Process Lasso) reset its priority 2-4 s after it lost the focus
  $env:FABULA_UI_UNLOAD_MINIMIZED_SECS = '6'
  try { $proc = Start-Process -FilePath $Exe -PassThru } finally { Remove-Item Env:FABULA_UI_UNLOAD_MINIMIZED_SECS }
  try {
    $visible = { [Fabula.Win]::VisibleWindowOf([uint32]$proc.Id) -ne [IntPtr]::Zero }
    if ($null -eq (Wait-Until $visible 30)) { throw 'No visible window after 30 s (unload check)' }
    Start-Sleep -Seconds 2
    [void][Fabula.Win]::ShowWindowAsync([Fabula.Win]::VisibleWindowOf([uint32]$proc.Id), 6) # SW_MINIMIZE
    $gone = Wait-Until { @(Get-Tree $proc.Id).Count -eq 1 } 20
    Start-Sleep -Seconds 4 # memory is given back 3 s after unloading
    $app = Get-Process -Id $proc.Id
    $taskbar = [Fabula.Win]::MinimizedWindowOf([uint32]$proc.Id)
    $unloaded = [ordered]@{
      unloaded     = $null -ne $gone
      processes    = @(Get-Tree $proc.Id).Count
      privateMB    = [math]::Round($app.PrivateMemorySize64 / 1MB, 1)
      workingSetMB = [math]::Round($app.WorkingSet64 / 1MB, 1)
      efficiency   = [Fabula.Win]::IsEconomical($app.Handle)
      priority     = "$($app.PriorityClass)"
      inTaskbar    = $taskbar -ne [IntPtr]::Zero
      restoreMs    = $null
      rounds       = 0
      efficiencyAfterRestore = $null
    }
    if ($taskbar -ne [IntPtr]::Zero) {
      $sw = [Diagnostics.Stopwatch]::StartNew()
      [void][Fabula.Win]::ShowWindowAsync($taskbar, 9) # SW_RESTORE, what a click on the taskbar does
      # the real window is there once the stand-in is gone
      $back = Wait-Until { $w = [Fabula.Win]::VisibleWindowOf([uint32]$proc.Id); $w -ne [IntPtr]::Zero -and $w -ne $taskbar } 15
      if ($null -ne $back) { $unloaded.restoreMs = [int]$sw.Elapsed.TotalMilliseconds; $unloaded.rounds = 1 }
      $unloaded.efficiencyAfterRestore = [Fabula.Win]::IsEconomical($app.Handle)
      # Unloading goes on beside the window's own events: when both wait for each other, it is only now and then
      # (an app hung in every second round, 2026-12-27).
      while ($unloaded.rounds -ge 1 -and $unloaded.rounds -lt 4) {
        Start-Sleep -Milliseconds 800
        [void][Fabula.Win]::ShowWindowAsync([Fabula.Win]::VisibleWindowOf([uint32]$proc.Id), 6)
        if ($null -eq (Wait-Until { @(Get-Tree $proc.Id).Count -eq 1 } 20)) { break }
        $taskbar = [Fabula.Win]::MinimizedWindowOf([uint32]$proc.Id)
        if (-not [Fabula.Win]::Responds($taskbar)) { break }
        [void][Fabula.Win]::ShowWindowAsync($taskbar, 9)
        if ($null -eq (Wait-Until { $w = [Fabula.Win]::VisibleWindowOf([uint32]$proc.Id); $w -ne [IntPtr]::Zero -and $w -ne $taskbar } 15)) { break }
        $unloaded.rounds++
      }
    }
  }
  finally {
    Start-Sleep -Milliseconds 500
    $w = [Fabula.Win]::VisibleWindowOf([uint32]$proc.Id)
    if ($w -ne [IntPtr]::Zero) { [void][Fabula.Win]::PostMessage($w, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) }
    if (-not $proc.WaitForExit(5000)) { Get-Tree $proc.Id | Stop-Process -Force -ErrorAction SilentlyContinue }
  }
}

Remove-Data
$warm = @($results | Where-Object run -gt 1)
if ($warm.Count -eq 0) { $warm = $results }
$median = { param($values) $s = @($values | Sort-Object); $s[[math]::Floor(($s.Count - 1) / 2)] }
$summary = [pscustomobject]@{
  exe                = $Exe
  coldStartMs        = $results[0].startMs
  warmStartMsMedian  = & $median ($warm.startMs)
  privateMBMedian    = & $median ($results.privateMB)
  workingSetMBMedian = & $median ($results.workingSetMB)
  idleCpuPctMedian   = & $median ($results.idleCpuPct) # a load that lasts shows in every run
  idleCpuPctMax      = ($results.idleCpuPct | Measure-Object -Maximum).Maximum
  processes          = $results[0].processes
  runs               = $results
  minimized          = $unloaded
}
$out = $summary | ConvertTo-Json -Depth 4
if ($Json) { $out | Set-Content -Path $Json -Encoding utf8 }
$out

param(
    [int]$Runs = 10,
    [string]$IfaBin = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$BenchDir = $PSScriptRoot
$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) "ifa_cross_bench_$PID"
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

if ([string]::IsNullOrEmpty($IfaBin)) {
    $candidates = @(
        (Join-Path $RepoRoot "target\release\ifa.exe"),
        (Join-Path $RepoRoot "target\agent-check\release\ifa.exe")
    )
    $IfaBin = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $IfaBin) {
        Push-Location $RepoRoot
        cargo build --release -p ifa-cli --bin ifa
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release -p ifa-cli failed (exit $LASTEXITCODE)" }
        Pop-Location
        $IfaBin = Join-Path $RepoRoot "target\release\ifa.exe"
    }
}

$BinInfo = Get-Item $IfaBin
# Copy binary outside `target/.../release` so `ifa build` resolves workspace from $PWD.
$RunIfa = Join-Path $TmpDir "ifa.exe"
Copy-Item $IfaBin $RunIfa -Force
Push-Location $RepoRoot

function Invoke-Checked([string]$label, [scriptblock]$cmd) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $out = & $cmd 2>&1
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if ($code -ne 0) {
        throw "Build/command step '$label' failed (exit $code):`n$($out -join "`n")"
    }
}

function Format-Stats([double[]]$vals) {
    $s = $vals | Sort-Object
    $n = $s.Length
    $med = if ($n % 2 -eq 1) { $s[[int]($n / 2)] } else { ($s[$n / 2 - 1] + $s[$n / 2]) / 2.0 }
    return ("med={0} ms (min={1}, max={2})" -f [math]::Round($med, 2), [math]::Round($s[0], 2), [math]::Round($s[$n - 1], 2))
}

function Bench-Wall([scriptblock]$cmd) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    & $cmd *> $null
    if ($LASTEXITCODE -ne 0) { $ErrorActionPreference = $prev; throw "Warmup failed (exit $LASTEXITCODE) for: $cmd" }
    $times = @()
    for ($i = 0; $i -lt $Runs; $i++) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        & $cmd *> $null
        $sw.Stop()
        if ($LASTEXITCODE -ne 0) { $ErrorActionPreference = $prev; throw "Run $i failed (exit $LASTEXITCODE) for: $cmd" }
        $times += $sw.Elapsed.TotalMilliseconds
    }
    $ErrorActionPreference = $prev
    return (Format-Stats $times)
}

function Bench-InProc([scriptblock]$cmd) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $warm = & $cmd 2>&1
    if ($LASTEXITCODE -ne 0) { $ErrorActionPreference = $prev; throw "Warmup failed (exit $LASTEXITCODE) for: $cmd`n$($warm -join "`n")" }
    $times = @()
    for ($i = 0; $i -lt $Runs; $i++) {
        $out = & $cmd 2>&1
        if ($LASTEXITCODE -ne 0) { $ErrorActionPreference = $prev; throw "Run $i failed (exit $LASTEXITCODE) for: $cmd`n$($out -join "`n")" }
        $matchLine = $out | Where-Object { $_.ToString().Trim() -match '^\d+(\.\d+)?$' } | Select-Object -First 1
        if ($null -eq $matchLine) {
            $ErrorActionPreference = $prev
            throw "No numeric elapsed ms line in output for: $cmd`nOutput: $($out -join "`n")"
        }
        $times += [double]($matchLine.ToString().Trim())
    }
    $ErrorActionPreference = $prev
    return (Format-Stats $times)
}

$PythonBin = "python"
$pyCore = Join-Path $env:LOCALAPPDATA "Python\pythoncore-3.15-64\python.exe"
if (Test-Path $pyCore) { $PythonBin = $pyCore }

$GitHead = (git rev-parse --short HEAD 2>$null)
$GitDirty = if ((git status --porcelain 2>$null).Count -gt 0) { "dirty" } else { "clean" }
$PyVer = (& $PythonBin --version 2>&1).ToString().Trim()
$NodeVer = (& node --version 2>&1).ToString().Trim()
$RustVer = (& rustc --version 2>&1).ToString().Trim()

Write-Host "=== Provenance ==="
Write-Host "  git      : $GitHead ($GitDirty)"
Write-Host "  ifa.exe  : $($BinInfo.FullName) (mtime=$($BinInfo.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')), bytes=$($BinInfo.Length))"
Write-Host "  cpu      : $env:PROCESSOR_IDENTIFIER"
Write-Host "  python   : $PyVer ($PythonBin)"
Write-Host "  node     : $NodeVer"
Write-Host "  rustc    : $RustVer"

Invoke-Checked "bytecode empty.ifa"       { & $RunIfa bytecode (Join-Path $BenchDir "empty.ifa") -o (Join-Path $TmpDir "empty.ifab") }
Invoke-Checked "build empty.ifa"          { & $RunIfa build (Join-Path $BenchDir "empty.ifa") -o (Join-Path $TmpDir "empty_ifa.exe") --offline }
Invoke-Checked "rustc empty.rs"           { rustc -O (Join-Path $BenchDir "empty.rs") -o (Join-Path $TmpDir "empty_rs.exe") }

Invoke-Checked "bytecode loop_sum_fn.ifa" { & $RunIfa bytecode (Join-Path $BenchDir "loop_sum_fn.ifa") -o (Join-Path $TmpDir "loop_sum_fn.ifab") }
Invoke-Checked "build loop_sum_fn.ifa"    { & $RunIfa build (Join-Path $BenchDir "loop_sum_fn.ifa") -o (Join-Path $TmpDir "loop_sum_fn_ifa.exe") --offline }
Invoke-Checked "bytecode call_dense.ifa"  { & $RunIfa bytecode (Join-Path $BenchDir "call_dense.ifa") -o (Join-Path $TmpDir "call_dense.ifab") }
Invoke-Checked "build call_dense.ifa"     { & $RunIfa build (Join-Path $BenchDir "call_dense.ifa") -o (Join-Path $TmpDir "call_dense_ifa.exe") --offline }
Invoke-Checked "bytecode str_concat.ifa"  { & $RunIfa bytecode (Join-Path $BenchDir "str_concat.ifa") -o (Join-Path $TmpDir "str_concat.ifab") }
Invoke-Checked "build str_concat.ifa"     { & $RunIfa build (Join-Path $BenchDir "str_concat.ifa") -o (Join-Path $TmpDir "str_concat_ifa.exe") --offline }
Invoke-Checked "rustc loop_sum_fn.rs"     { rustc -O (Join-Path $BenchDir "loop_sum_fn.rs") -o (Join-Path $TmpDir "loop_sum_fn_rs.exe") }
Invoke-Checked "rustc call_dense.rs"      { rustc -O (Join-Path $BenchDir "call_dense.rs") -o (Join-Path $TmpDir "call_dense_rs.exe") }
Invoke-Checked "rustc str_concat.rs"      { rustc -O (Join-Path $BenchDir "str_concat.rs") -o (Join-Path $TmpDir "str_concat_rs.exe") }

Write-Host "=== Startup Baseline ($Runs runs) ==="
Write-Host "  ifa runb : $(Bench-Wall { & $RunIfa runb (Join-Path $TmpDir 'empty.ifab') --force })"
Write-Host "  ifa build: $(Bench-Wall { & (Join-Path $TmpDir 'empty_ifa.exe') })"
Write-Host "  python   : $(Bench-Wall { & $PythonBin -c 'pass' })"
Write-Host "  node     : $(Bench-Wall { & node -e '0' })"
Write-Host "  rust -O  : $(Bench-Wall { & (Join-Path $TmpDir 'empty_rs.exe') })"

Write-Host "=== loop_sum_fn (5M iters inside fn, $Runs runs) ==="
Write-Host "  ifa runb  (wall)  : $(Bench-Wall { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time })"
Write-Host "  ifa build (wall)  : $(Bench-Wall { & (Join-Path $TmpDir 'loop_sum_fn_ifa.exe') })"
Write-Host "  python    (wall)  : $(Bench-Wall { & $PythonBin (Join-Path $BenchDir 'loop_sum_fn.py') })"
Write-Host "  node      (wall)  : $(Bench-Wall { & node (Join-Path $BenchDir 'loop_sum_fn.js') })"
Write-Host "  rust -O   (wall)  : $(Bench-Wall { & (Join-Path $TmpDir 'loop_sum_fn_rs.exe') })"
Write-Host "  ifa runb  (inproc): $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time })"
Write-Host "  ifa build (inproc): $(Bench-InProc { & (Join-Path $TmpDir 'loop_sum_fn_ifa.exe') })"
Write-Host "  python    (inproc): $(Bench-InProc { & $PythonBin (Join-Path $BenchDir 'loop_sum_fn.py') })"
Write-Host "  node      (inproc): $(Bench-InProc { & node (Join-Path $BenchDir 'loop_sum_fn.js') })"
Write-Host "  rust -O   (inproc): $(Bench-InProc { & (Join-Path $TmpDir 'loop_sum_fn_rs.exe') })"

$WitnessOut = Join-Path $TmpDir "bench_witness.json"
Write-Host "=== Governed Overhead: loop_sum_fn (5M iters, inproc, $Runs runs) ==="
Write-Host "  default             : $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time })"
Write-Host "  --fuel 200000000    : $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time --fuel 200000000 })"
Write-Host "  --witness           : $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time --witness $WitnessOut })"
Write-Host "  --quantum 4096      : $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time --quantum 4096 })"
Write-Host "  fuel+witness+quantum: $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'loop_sum_fn.ifab') --force --allow-time --fuel 200000000 --witness $WitnessOut --quantum 4096 })"

Write-Host "=== call_dense (fib(28), ~1.03M calls, $Runs runs) ==="
Write-Host "  ifa runb  (wall)  : $(Bench-Wall { & $RunIfa runb (Join-Path $TmpDir 'call_dense.ifab') --force --allow-time })"
Write-Host "  ifa build (wall)  : $(Bench-Wall { & (Join-Path $TmpDir 'call_dense_ifa.exe') })"
Write-Host "  python    (wall)  : $(Bench-Wall { & $PythonBin (Join-Path $BenchDir 'call_dense.py') })"
Write-Host "  node      (wall)  : $(Bench-Wall { & node (Join-Path $BenchDir 'call_dense.js') })"
Write-Host "  rust -O   (wall)  : $(Bench-Wall { & (Join-Path $TmpDir 'call_dense_rs.exe') })"
Write-Host "  ifa runb  (inproc): $(Bench-InProc { & $RunIfa runb (Join-Path $TmpDir 'call_dense.ifab') --force --allow-time })"
Write-Host "  ifa build (inproc): $(Bench-InProc { & (Join-Path $TmpDir 'call_dense_ifa.exe') })"
Write-Host "  python    (inproc): $(Bench-InProc { & $PythonBin (Join-Path $BenchDir 'call_dense.py') })"
Write-Host "  node      (inproc): $(Bench-InProc { & node (Join-Path $BenchDir 'call_dense.js') })"
Write-Host "  rust -O   (inproc): $(Bench-InProc { & (Join-Path $TmpDir 'call_dense_rs.exe') })"

Write-Host "=== str_concat (10k iters, $Runs runs) ==="
Write-Host "  ifa runb : $(Bench-Wall { & $RunIfa runb (Join-Path $TmpDir 'str_concat.ifab') --force })"
Write-Host "  ifa build: $(Bench-Wall { & (Join-Path $TmpDir 'str_concat_ifa.exe') })"
Write-Host "  python   : $(Bench-Wall { & $PythonBin (Join-Path $BenchDir 'str_concat.py') })"
Write-Host "  node     : $(Bench-Wall { & node (Join-Path $BenchDir 'str_concat.js') })"
Write-Host "  rust -O  : $(Bench-Wall { & (Join-Path $TmpDir 'str_concat_rs.exe') })"

Pop-Location

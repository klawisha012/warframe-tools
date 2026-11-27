<#
.SYNOPSIS
Manage the local Graphify file watcher for automatic graph invalidation and rebuilds.

.EXAMPLE
.\scripts\graphify-watch.ps1 start
.\scripts\graphify-watch.ps1 status
.\scripts\graphify-watch.ps1 stop
.\scripts\graphify-watch.ps1 run
.\scripts\graphify-watch.ps1 rebuild
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet("start", "stop", "status", "run", "rebuild")]
    [string]$Action = "status",

    [double]$Debounce = 2.0
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$OutDir = Join-Path $RepoRoot "graphify-out"
$PidFile = Join-Path $OutDir ".watch.pid"
$LogFile = Join-Path $OutDir "watch.log"

function Resolve-GraphifyExe {
    $cmd = Get-Command graphify -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $candidates = @(
        (Join-Path $HOME ".local\bin\graphify.exe"),
        (Join-Path $HOME "AppData\Roaming\uv\tools\graphifyy\Scripts\graphify.exe")
    )
    foreach ($cand in $candidates) {
        if (Test-Path $cand) { return $cand }
    }
    throw "graphify executable not found. Install with: uv tool install 'graphifyy[watch,pdf,mcp,sql]'"
}

function Get-RunningWatcher {
    if (-not (Test-Path $PidFile)) { return $null }
    $raw = (Get-Content -Path $PidFile -ErrorAction SilentlyContinue | Select-Object -First 1)
    if (-not $raw) { return $null }
    $watcherPid = 0
    if (-not [int]::TryParse($raw.Trim(), [ref]$watcherPid)) { return $null }
    $proc = Get-Process -Id $watcherPid -ErrorAction SilentlyContinue
    if ($null -eq $proc) {
        Remove-Item -Force $PidFile -ErrorAction SilentlyContinue
        return $null
    }
    return $proc
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$GraphifyExe = Resolve-GraphifyExe

switch ($Action) {
    "status" {
        $proc = Get-RunningWatcher
        if ($proc) {
            Write-Output "graphify watch: RUNNING (PID $($proc.Id), log: $LogFile)"
        } else {
            Write-Output "graphify watch: STOPPED"
        }
    }

    "start" {
        $existing = Get-RunningWatcher
        if ($existing) {
            Write-Output "graphify watch: already running (PID $($existing.Id))"
            exit 0
        }

        $env:PYTHONHASHSEED = "0"
        $errLog = "$LogFile.err"
        $proc = Start-Process -FilePath $GraphifyExe `
            -ArgumentList @("watch", ".", "--debounce", "$Debounce") `
            -WorkingDirectory $RepoRoot `
            -WindowStyle Hidden `
            -RedirectStandardOutput $LogFile `
            -RedirectStandardError $errLog `
            -PassThru

        [System.IO.File]::WriteAllText($PidFile, "$($proc.Id)", (New-Object System.Text.UTF8Encoding $false))
        Start-Sleep -Milliseconds 600
        if ($proc.HasExited) {
            Remove-Item -Force $PidFile -ErrorAction SilentlyContinue
            $errText = if (Test-Path $errLog) { Get-Content -Raw $errLog } else { "" }
            throw "graphify watch exited immediately (code $($proc.ExitCode)): $errText"
        }
        Write-Output "graphify watch: STARTED (PID $($proc.Id), debounce ${Debounce}s, log: $LogFile)"
    }

    "stop" {
        $proc = Get-RunningWatcher
        if (-not $proc) {
            Write-Output "graphify watch: already stopped"
            exit 0
        }
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        Remove-Item -Force $PidFile -ErrorAction SilentlyContinue
        Write-Output "graphify watch: STOPPED (PID $($proc.Id))"
    }

    "run" {
        Push-Location $RepoRoot
        try {
            $env:PYTHONHASHSEED = "0"
            & $GraphifyExe watch . --debounce $Debounce
        } finally {
            Pop-Location
        }
    }

    "rebuild" {
        Push-Location $RepoRoot
        try {
            $env:PYTHONHASHSEED = "0"
            & $GraphifyExe update .
        } finally {
            Pop-Location
        }
    }
}

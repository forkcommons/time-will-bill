param(
    [Parameter(Mandatory = $true)][string]$OldSetup,
    [Parameter(Mandatory = $true)][string]$NewSetup,
    [int]$Port = 18088
)

$ErrorActionPreference = 'Stop'

function Fail([string]$Message) {
    Write-Host "FAIL: $Message" -ForegroundColor Red
    if ($script:Base -and (Test-Path $script:Base)) {
        Write-Host "Test folder: $script:Base"
        Get-ChildItem -Path $script:Base -Filter '*.log' -ErrorAction SilentlyContinue | ForEach-Object {
            Write-Host "--- $($_.Name) (tail)"
            Get-Content -Path $_.FullName -Tail 30 -ErrorAction SilentlyContinue
        }
    }
    throw $Message
}

function Wait-Health([string]$PortNumber, [string]$ExpectedVersion, [int]$Seconds = 60) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    $last = ''
    while ((Get-Date) -lt $deadline) {
        try {
            $reply = Invoke-RestMethod -UseBasicParsing -TimeoutSec 3 -Uri "http://127.0.0.1:$PortNumber/api/v1/health"
            $last = ($reply | ConvertTo-Json -Compress)
            if (($reply.ok -eq $true -or $reply.status -eq 'healthy') -and $reply.version -eq $ExpectedVersion) {
                return $reply
            }
        } catch {
            $last = $_.Exception.Message
        }
        Start-Sleep -Milliseconds 500
    }
    Fail "health check failed for version $ExpectedVersion on port $PortNumber (last: $last)"
}

function Start-Twb([string]$AppDir, [string]$DataDir, [int]$PortNumber) {
    $exe = Join-Path $AppDir 'twb.exe'
    $arguments = "--data `"$DataDir`" --port $PortNumber --listen 127.0.0.1 --no-browser"
    return Start-Process -FilePath $exe -ArgumentList $arguments -PassThru -WindowStyle Hidden
}

function Stop-Twb($Process) {
    if ($null -ne $Process) {
        try {
            if (-not $Process.HasExited) {
                Stop-Process -Id $Process.Id -Force
                $Process.WaitForExit(10000) | Out-Null
            }
        } catch {
        }
    }
}

function Invoke-Setup([string]$Setup, [string]$Label) {
    $log = Join-Path $script:Base "$Label.log"
    $argLine = "/CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$script:App`" /DATA=`"$script:Data`" /PORT=$Port /LOG=`"$log`""
    $result = Start-Process -FilePath $Setup -ArgumentList $argLine -Wait -PassThru
    if ($result.ExitCode -ne 0) {
        Fail "$Label exit code $($result.ExitCode), log $log"
    }
}

$tempRoot = $env:RUNNER_TEMP
if ([string]::IsNullOrWhiteSpace($tempRoot)) { $tempRoot = [System.IO.Path]::GetTempPath() }
$script:Base = Join-Path $tempRoot ("twb-win-test-" + [guid]::NewGuid().ToString('N'))
$script:App = Join-Path $script:Base 'app'
$script:Data = Join-Path $script:Base 'data'
$menuLink = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Time Will Bill.url'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$process = $null

try {
    if (Get-Service -Name 'TimeWillBill' -ErrorAction SilentlyContinue) {
        Fail 'the office service TimeWillBill exists before the test; this computer must be clean'
    }
    if (Test-Path $menuLink) { Remove-Item -Path $menuLink -Force }
    $existingRun = Get-ItemProperty -Path $runKey -Name 'Time Will Bill' -ErrorAction SilentlyContinue
    if ($null -ne $existingRun) {
        Remove-ItemProperty -Path $runKey -Name 'Time Will Bill' -Force
        Fail 'a Time Will Bill start with Windows entry existed before the test'
    }

    New-Item -ItemType Directory -Path $script:Base -Force | Out-Null

    Invoke-Setup -Setup $OldSetup -Label 'install-0.1.0'
    if (-not (Test-Path (Join-Path $script:App 'twb.exe'))) { Fail 'twb.exe missing after install' }
    if (-not (Test-Path $script:Data)) { Fail 'data folder missing after install' }
    $info = Get-Content (Join-Path $script:App 'install.json') -Raw | ConvertFrom-Json
    if ($info.mode -ne 'user') { Fail "mode is $($info.mode), expected user" }
    if ($info.port -ne $Port) { Fail "port is $($info.port), expected $Port" }
    if (-not (Test-Path $menuLink)) { Fail 'Start menu link missing after install' }
    $runValue = (Get-ItemProperty -Path $runKey -Name 'Time Will Bill' -ErrorAction Stop).'Time Will Bill'
    if ($runValue -notmatch 'twb\.exe') { Fail 'start with Windows entry is wrong' }

    $version = (& (Join-Path $script:App 'twb.exe') --version).Trim()
    if ($version -ne 'twb 0.1.0') { Fail "installed version is '$version', expected twb 0.1.0" }

    $process = Start-Twb -AppDir $script:App -DataDir $script:Data -PortNumber $Port
    Wait-Health -PortNumber $Port -ExpectedVersion '0.1.0' | Out-Null
    Set-Content -Path (Join-Path $script:Data 'keep.txt') -Value 'keep' -NoNewline

    Stop-Twb $process
    $process = Start-Twb -AppDir $script:App -DataDir $script:Data -PortNumber $Port
    Wait-Health -PortNumber $Port -ExpectedVersion '0.1.0' | Out-Null
    if ((Get-Content (Join-Path $script:Data 'keep.txt') -Raw) -ne 'keep') { Fail 'data file changed after restart' }

    Stop-Twb $process
    $process = $null
    Invoke-Setup -Setup $NewSetup -Label 'update-0.1.1'
    $info = Get-Content (Join-Path $script:App 'install.json') -Raw | ConvertFrom-Json
    if ($info.version -ne '0.1.1') { Fail "updated install.json says $($info.version)" }
    $version = (& (Join-Path $script:App 'twb.exe') --version).Trim()
    if ($version -ne 'twb 0.1.1') { Fail "updated version is '$version', expected twb 0.1.1" }
    if ((Get-Content (Join-Path $script:Data 'keep.txt') -Raw) -ne 'keep') { Fail 'data file lost after update' }

    $process = Start-Twb -AppDir $script:App -DataDir $script:Data -PortNumber $Port
    Wait-Health -PortNumber $Port -ExpectedVersion '0.1.1' | Out-Null
    Stop-Twb $process
    $process = $null

    $uninstaller = Join-Path $script:App 'unins000.exe'
    $uninstallLog = Join-Path $script:Base 'uninstall.log'
    $result = Start-Process -FilePath $uninstaller -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$uninstallLog`"" -Wait -PassThru
    if ($result.ExitCode -ne 0) { Fail "uninstaller exit code $($result.ExitCode)" }
    $deadline = (Get-Date).AddSeconds(60)
    while ((Test-Path $script:App) -and ((Get-Date) -lt $deadline)) {
        Start-Sleep -Milliseconds 500
    }
    Start-Sleep -Seconds 1
    if (Test-Path $script:App) { Fail 'app folder still there after remove' }
    if ((Get-Content (Join-Path $script:Data 'keep.txt') -Raw) -ne 'keep') { Fail 'data was not kept after remove' }
    if (Test-Path $menuLink) { Fail 'Start menu link still there after remove' }
    if ($null -ne (Get-ItemProperty -Path $runKey -Name 'Time Will Bill' -ErrorAction SilentlyContinue)) {
        Fail 'start with Windows entry still there after remove'
    }
    if (Get-Service -Name 'TimeWillBill' -ErrorAction SilentlyContinue) {
        Fail 'a service was made by the one-person install'
    }
    Write-Host 'PASS: Windows one-person install, start, health, restart, update, remove, data kept.'
} finally {
    Stop-Twb $process
    if ($script:Base -and (Test-Path $script:Base)) {
        Remove-Item -Path $script:Base -Recurse -Force -ErrorAction SilentlyContinue
    }
}

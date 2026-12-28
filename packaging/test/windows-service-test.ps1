param(
    [Parameter(Mandatory = $true)][string]$OldSetup,
    [Parameter(Mandatory = $true)][string]$NewSetup,
    [int]$Port = 18089
)

$ErrorActionPreference = 'Stop'
$serviceName = 'TimeWillBill'
$ruleName = 'Time Will Bill'

function Fail([string]$Message) {
    Write-Host "FAIL: $Message" -ForegroundColor Red
    if ($script:Base -and (Test-Path $script:Base)) {
        Write-Host "Test folder: $script:Base"
        Get-ChildItem -Path $script:Base -Filter '*.log' -ErrorAction SilentlyContinue | ForEach-Object {
            Write-Host "--- $($_.Name) (tail)"
            Get-Content -Path $_.FullName -Tail 40 -ErrorAction SilentlyContinue
        }
    }
    throw $Message
}

function Wait-Health([string]$PortNumber, [string]$ExpectedVersion, [int]$Seconds = 90) {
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

function Invoke-Setup([string]$Setup, [string]$Label) {
    $log = Join-Path $script:Base "$Label.log"
    $argLine = "/ALLUSERS /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$script:App`" /DATA=`"$script:Data`" /PORT=$Port /LOG=`"$log`""
    $result = Start-Process -FilePath $Setup -ArgumentList $argLine -Wait -PassThru
    if ($result.ExitCode -ne 0) {
        Fail "$Label exit code $($result.ExitCode), log $log"
    }
}

function Firewall-Rule-Present {
    $output = & netsh advfirewall firewall show rule "name=$ruleName" 2>&1
    $exit = $LASTEXITCODE
    $global:LASTEXITCODE = 0
    return ($exit -eq 0) -and (($output | Out-String) -match [regex]::Escape($ruleName))
}

$tempRoot = $env:RUNNER_TEMP
if ([string]::IsNullOrWhiteSpace($tempRoot)) { $tempRoot = [System.IO.Path]::GetTempPath() }
$script:Base = Join-Path $tempRoot ("twb-win-service-" + [guid]::NewGuid().ToString('N'))
$script:App = Join-Path $script:Base 'app'
$script:Data = Join-Path $script:Base 'data'
$uninstallLog = Join-Path $script:Base 'uninstall.log'

try {
    if (-not (Test-Path $script:Base)) { New-Item -ItemType Directory -Path $script:Base -Force | Out-Null }
    Invoke-Setup -Setup $OldSetup -Label 'install-0.1.0'
    $info = Get-Content (Join-Path $script:App 'install.json') -Raw | ConvertFrom-Json
    if ($info.mode -ne 'service') { Fail "mode is $($info.mode), expected service" }
    if ($info.listen -ne '127.0.0.1') { Fail "listen is $($info.listen), expected 127.0.0.1" }
    $service = Get-Service -Name $serviceName -ErrorAction Stop
    if ($service.Status -ne 'Running') { Fail "service status is $($service.Status)" }
    Wait-Health -PortNumber $Port -ExpectedVersion '0.1.0' | Out-Null
    if (Firewall-Rule-Present) { Fail 'a firewall rule was added for the local-only choice' }
    Set-Content -Path (Join-Path $script:Data 'keep.txt') -Value 'keep' -NoNewline

    Stop-Service -Name $serviceName -Force
    $service.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(30))
    Start-Service -Name $serviceName
    Wait-Health -PortNumber $Port -ExpectedVersion '0.1.0' | Out-Null
    if ((Get-Content (Join-Path $script:Data 'keep.txt') -Raw) -ne 'keep') { Fail 'data file changed after service restart' }

    Invoke-Setup -Setup $NewSetup -Label 'update-0.1.1'
    $service = Get-Service -Name $serviceName -ErrorAction Stop
    $service.Refresh()
    if ($service.Status -ne 'Running') { Fail "service status after update is $($service.Status)" }
    $version = (& (Join-Path $script:App 'twb.exe') --version).Trim()
    if ($version -ne 'twb 0.1.1') { Fail "updated version is '$version', expected twb 0.1.1" }
    Wait-Health -PortNumber $Port -ExpectedVersion '0.1.1' | Out-Null
    if ((Get-Content (Join-Path $script:Data 'keep.txt') -Raw) -ne 'keep') { Fail 'data file lost after update' }

    $uninstaller = Join-Path $script:App 'unins000.exe'
    $result = Start-Process -FilePath $uninstaller -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$uninstallLog`"" -Wait -PassThru
    if ($result.ExitCode -ne 0) { Fail "uninstaller exit code $($result.ExitCode)" }
    $deadline = (Get-Date).AddSeconds(60)
    while ((Test-Path $script:App) -and ((Get-Date) -lt $deadline)) {
        Start-Sleep -Milliseconds 500
    }
    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Service -Name $serviceName -ErrorAction SilentlyContinue) -and ((Get-Date) -lt $deadline)) {
        Start-Sleep -Milliseconds 500
    }
    Start-Sleep -Seconds 2
    if (Get-Service -Name $serviceName -ErrorAction SilentlyContinue) { Fail 'service still exists after remove' }
    if (Test-Path $script:App) { Fail 'app folder still there after remove' }
    if ((Get-Content (Join-Path $script:Data 'keep.txt') -Raw) -ne 'keep') { Fail 'data was not kept after remove' }
    if (Firewall-Rule-Present) { Fail 'firewall rule still there after remove' }
    Write-Host 'PASS: Windows office service install, start, health, restart, update, remove, data kept.'
} finally {
    if (Get-Service -Name $serviceName -ErrorAction SilentlyContinue) {
        Stop-Service -Name $serviceName -Force -ErrorAction SilentlyContinue
    }
    if ($script:Base -and (Test-Path $script:Base)) {
        Remove-Item -Path $script:Base -Recurse -Force -ErrorAction SilentlyContinue
    }
}
exit 0

[CmdletBinding()]
param(
    [string]$DeployHost = '',
    [string]$DeployDir = '',
    [int]$HealthTimeoutSeconds = 90
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$envDeployPath = Join-Path $repoRoot '.env.deploy'

# Load .env.deploy if present
$fileHost = ''
$fileDir = ''
if (Test-Path $envDeployPath) {
    foreach ($rawLine in Get-Content -Path $envDeployPath -Encoding UTF8) {
        $line = $rawLine.Trim()
        if (-not $line -or $line.StartsWith('#')) { continue }
        $idx = $line.IndexOf('=')
        if ($idx -lt 1) { continue }
        $key = $line.Substring(0, $idx).Trim()
        $val = $line.Substring($idx + 1).Trim().Trim('"').Trim("'")
        if ($key -eq 'DEPLOY_HOST') { $fileHost = $val }
        elseif ($key -eq 'DEPLOY_DIR') { $fileDir = $val }
    }
}

if (-not $DeployHost) {
    if ($fileHost) {
        $DeployHost = $fileHost
    } else {
        throw "Falta DEPLOY_HOST. Copia .env.deploy.example a .env.deploy o pasa -DeployHost usuario@ip."
    }
}
if (-not $DeployDir) {
    $DeployDir = if ($fileDir) { $fileDir } else { '~/roku-tv-web-remote' }
}

if ($DeployDir -eq '~') {
    $remoteDirExpr = '$HOME'
} elseif ($DeployDir.StartsWith('~/')) {
    $remoteDirExpr = '$HOME/' + $DeployDir.Substring(2)
} else {
    $remoteDirExpr = $DeployDir
}

$hostIp = if ($DeployHost.Contains('@')) { $DeployHost.Split('@', 2)[1] } else { $DeployHost }

Write-Host "==> Target: $DeployHost ($DeployDir)" -ForegroundColor Cyan

# 1. Verify tar.exe and ssh.exe
if (-not (Get-Command 'tar.exe' -ErrorAction SilentlyContinue)) {
    throw 'tar.exe was not found in PATH.'
}
if (-not (Get-Command 'ssh.exe' -ErrorAction SilentlyContinue)) {
    throw 'ssh.exe was not found in PATH.'
}

# 2. Pre-flight SSH + Docker check
Write-Host '==> Checking SSH and Docker on remote host...' -ForegroundColor Cyan
$preflightCmd = 'command -v docker >/dev/null 2>&1 && docker compose version >/dev/null 2>&1'
& ssh.exe -o ConnectTimeout=10 $DeployHost $preflightCmd
if ($LASTEXITCODE -ne 0) {
    throw "SSH or Docker Compose pre-flight check failed on $DeployHost."
}

# 3. Package clean project archive (preserving remote data/ and .env)
$tempArchive = Join-Path ([System.IO.Path]::GetTempPath()) ("roku-deploy-{0}.tar.gz" -f [System.Guid]::NewGuid().ToString('N'))

try {
    Write-Host '==> Packaging project with tar.exe...' -ForegroundColor Cyan
    & tar.exe `
        --exclude='target' `
        --exclude='data' `
        --exclude='.git' `
        --exclude='.env*' `
        --exclude='certs' `
        --exclude='*_plan.md' `
        --exclude='*.log' `
        -czf $tempArchive `
        -C $repoRoot .
    if ($LASTEXITCODE -ne 0) {
        throw 'tar.exe failed while creating deployment archive.'
    }

    # 4. Upload and extract archive via cmd.exe binary stdin redirection (safe in PS 5.1)
    Write-Host "==> Uploading and extracting to $DeployDir..." -ForegroundColor Cyan
    $extractRemoteCmd = "TARGET_DIR=`"$remoteDirExpr`" && mkdir -p `"`$TARGET_DIR`" `"`$TARGET_DIR/data`" && tar -xzf - -C `"`$TARGET_DIR`""
    & cmd.exe /c "ssh.exe $DeployHost `"$extractRemoteCmd`" < `"$tempArchive`""
    if ($LASTEXITCODE -ne 0) {
        throw 'Failed to upload/extract archive to remote host.'
    }
}
finally {
    if (Test-Path $tempArchive) {
        Remove-Item -Path $tempArchive -Force -ErrorAction SilentlyContinue
    }
}

# 5. Build and start container
Write-Host '==> Running docker compose up -d --build...' -ForegroundColor Cyan
$composeCmd = "TARGET_DIR=`"$remoteDirExpr`" && cd `"`$TARGET_DIR`" && docker compose up -d --build"
& ssh.exe $DeployHost $composeCmd
if ($LASTEXITCODE -ne 0) {
    throw 'docker compose up -d --build failed on remote host.'
}

# 6. Wait for container healthcheck
Write-Host '==> Waiting for container roku-tv-web-remote to become healthy...' -ForegroundColor Cyan
$deadline = (Get-Date).AddSeconds($HealthTimeoutSeconds)
$isHealthy = $false

while ((Get-Date) -lt $deadline) {
    $status = (& ssh.exe $DeployHost "docker inspect --format '{{.State.Health.Status}}' roku-tv-web-remote 2>/dev/null" | Out-String).Trim()
    if ($status -eq 'healthy') {
        $isHealthy = $true
        break
    }
    if ($status -eq 'unhealthy') {
        throw 'Container roku-tv-web-remote reported status: unhealthy.'
    }
    Write-Host "    current status: $status" -ForegroundColor DarkGray
    Start-Sleep -Seconds 3
}

if (-not $isHealthy) {
    throw "Timed out after ${HealthTimeoutSeconds}s waiting for roku-tv-web-remote to become healthy."
}

# 7. Verify HTTP health endpoint
$healthUrl = "http://${hostIp}:8090/api/health"
Write-Host "==> Checking $healthUrl ..." -ForegroundColor Cyan
$resp = Invoke-WebRequest -Uri $healthUrl -UseBasicParsing -TimeoutSec 10
if ($resp.StatusCode -ne 200) {
    throw "Health endpoint returned HTTP $($resp.StatusCode)"
}

Write-Host "==> Deploy succeeded! App is healthy at http://${hostIp}:8090" -ForegroundColor Green

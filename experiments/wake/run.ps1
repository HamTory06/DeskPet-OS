# Windows / Python 3.11 x64 / Microsoft Heami Desktop (Korean).
# Usage: & .\experiments\wake\run.ps1 -Work 'E:\isolated-wake-trial'
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Work)
$ErrorActionPreference = 'Stop'
$location = [IO.Path]::GetFullPath($Work)
if ([IO.Path]::GetPathRoot($location) -eq [IO.Path]::GetPathRoot($env:WINDIR) -or
    $location.StartsWith('\\') -or $location -eq [IO.Path]::GetPathRoot($location)) {
    throw 'Choose a local, non-system scratch folder with at least 550 MB free.'
}
if (Test-Path -LiteralPath $location) {
    if ((Get-Item -LiteralPath $location -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Use a direct local folder.'
    }
    if (Get-ChildItem -Force -LiteralPath $location) { throw 'Use an empty, dedicated folder.' }
} else {
    [void][IO.Directory]::CreateDirectory($location)
}
$old = @{}
foreach ($key in 'TMP','TEMP','TMPDIR','OPENBLAS_NUM_THREADS','OMP_NUM_THREADS') {
    $old[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
}
Push-Location -LiteralPath $location
try {
    $env:TMP = $location
    $env:TEMP = $location
    $env:TMPDIR = $location
    $env:OPENBLAS_NUM_THREADS = '1'
    $env:OMP_NUM_THREADS = '1'
    & py.exe -3.11 -B -s -E -X utf8 (Join-Path $PSScriptRoot 'prepare.py')
    if ($LASTEXITCODE) { throw 'Dependency or manifest verification failed.' }
    & (Join-Path $PSScriptRoot 'speak.ps1')
    foreach ($stage in 'template.py','evaluate.py','analyze.py') {
        & py.exe -3.11 -B -s -E -X utf8 (Join-Path $PSScriptRoot $stage)
        if ($LASTEXITCODE) { throw "Stage failed: $stage" }
    }
    $bytes = (Get-ChildItem -Recurse -File -LiteralPath $location | Measure-Object Length -Sum).Sum
    Write-Output ("Local scratch bytes: {0}" -f $bytes)
} finally {
    Pop-Location
    foreach ($key in $old.Keys) {
        [Environment]::SetEnvironmentVariable($key, $old[$key], 'Process')
    }
}

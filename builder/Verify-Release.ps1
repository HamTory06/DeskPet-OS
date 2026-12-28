[CmdletBinding()]
param([string]$Folder = $PSScriptRoot)
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path -LiteralPath $Folder).Path.TrimEnd('\')+'\'
$count=0
foreach($row in Get-Content -LiteralPath (Join-Path $base 'SHA256SUMS') -Encoding UTF8) {
    if ($row -notmatch '^([a-fA-F0-9]{64})  ([^:]+)$') { throw 'Invalid checksum entry.' }
    $digest = $Matches[1]
    $name = $Matches[2]
    $target = [IO.Path]::GetFullPath((Join-Path $base $name))
    if (-not $target.StartsWith($base, [StringComparison]::OrdinalIgnoreCase)) {throw 'Invalid path.'}
    if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $digest) {throw "Mismatch $name"}
    $count += 1
}
if ($count -lt 1) {throw 'No files checked.'}
Write-Output "Verified $count files."

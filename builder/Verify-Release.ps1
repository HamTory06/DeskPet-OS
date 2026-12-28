[CmdletBinding()]
param([string]$Folder = $PSScriptRoot,[switch]$All)
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path -LiteralPath $Folder).Path.TrimEnd('\')+'\'
$count=0
$list = if($All){'LOCAL-SHA256SUMS'}else{'SHA256SUMS'}
foreach($row in Get-Content -LiteralPath (Join-Path $base $list) -Encoding UTF8) {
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

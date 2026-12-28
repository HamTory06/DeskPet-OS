# Repoint a relocated folder for Raspberry Pi Imager. Never writes a device.
[CmdletBinding()]
param([string]$Folder = $PSScriptRoot)
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path -LiteralPath $Folder).Path
$source = Join-Path $base 'DeskPet-OS-1.0.rpi-imager-manifest'
$image = Get-Item -LiteralPath (Join-Path $base 'DeskPet-OS-1.0-arm64.img.xz')
$manifest = Get-Content -LiteralPath $source -Raw -Encoding UTF8 | ConvertFrom-Json
if (@($manifest.os_list).Count -ne 1) { throw 'Unexpected image list' }
$entry = $manifest.os_list[0]
if ($entry.init_format -ne 'cloudinit-rpi' -or $entry.image_download_size -ne $image.Length -or
    (Get-FileHash -LiteralPath $image.FullName -Algorithm SHA256).Hash -ne $entry.image_download_sha256) {
    throw 'Image verification failed. Restore the original distribution.'
}
$entry.url = [System.Uri]::new($image.FullName).AbsoluteUri
$local = Join-Path $base 'DeskPet-OS-1.0-local.rpi-imager-manifest'
[System.IO.File]::WriteAllText($local,($manifest | ConvertTo-Json -Depth 16),[System.Text.UTF8Encoding]::new($false))
Write-Output $local

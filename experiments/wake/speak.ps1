# File-only speech synthesis. Never set an audio device, volume or registry key.
$ErrorActionPreference = "Stop"
$work = (Get-Location).ProviderPath
if (($work -ne $env:TEMP) -or ($work -ne $env:TMP)) { throw "Scratch environment mismatch" }
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $work "utterances.json") | ConvertFrom-Json
$voice = New-Object -ComObject SAPI.SpVoice
try {
    $token = $voice.GetVoices() | Where-Object {
        $_.GetDescription() -eq "Microsoft Heami Desktop - Korean"
    } | Select-Object -First 1
    if ($null -eq $token) { throw "Install the local Korean Heami SAPI voice before testing." }
    $voice.Voice = $token
    $count = 0
    foreach ($row in $manifest) {
        if (($row.name -notmatch '^(wake|similar|general)-[0-9]{2}-[+-][024]\.wav$') -or
            ($row.rate -notin -4,-2,0,2,4) -or ($row.text.Length -gt 60)) {
            throw "Unexpected utterance"
        }
        $path = Join-Path (Join-Path $work "wav") $row.name
        if (Test-Path -LiteralPath $path) { throw "Use a fresh scratch directory" }
        $stream = New-Object -ComObject SAPI.SpFileStream
        $stream.Format.Type = 18  # SAFT16kHz16BitMono
        $stream.Open($path, 3, $false)  # SSFMCreateForWrite
        try {
            $voice.AllowAudioOutputFormatChangesOnNextSet = $false
            $voice.AudioOutputStream = $stream
            $voice.Rate = $row.rate
            if (-not [object]::ReferenceEquals($voice.AudioOutputStream, $stream) -or
                $voice.AudioOutputStream.Format.Type -ne 18 -or
                $voice.Voice.GetDescription() -ne "Microsoft Heami Desktop - Korean") {
                throw "WAV file output not confirmed"
            }
            [void]$voice.Speak($row.text, 16)  # SVSFIsNotXML, synchronous
            $count += 1
        } finally {
            $stream.Close()
        }
    }
    Write-Output ("SAPI WAV files written: {0}" -f $count)
} finally {
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($voice)
}

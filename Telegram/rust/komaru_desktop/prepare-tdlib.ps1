[CmdletBinding()]
param(
    [switch] $PromptApi,
    [string] $CMakeCache = (Join-Path $PSScriptRoot '..\..\..\out\CMakeCache.txt'),
    [string] $Destination = (Join-Path $env:LOCALAPPDATA 'KomaruGram\Rust\tdlib-win-x64-1.8.71')
)

$ErrorActionPreference = 'Stop'
$files = @{
    'tdjson.dll' = '468A07D3D597F602D9FADF8233D7B95058320A018672F19B4B61E863BD3C9879'
    'libcrypto-3-x64.dll' = '4AF95F1D619DA2B541E8A4AD2A9536DF7ECBB305D7C03D45757FA1994BDBE6CD'
    'libssl-3-x64.dll' = '950C90E9989068FBF471C474DFFB2CE0DD9E2B49C5ADBD6218430910C04ABE43'
    'libz.dll' = '474A109AC4D001296E54B6A792D78F7B0AEE11EC1B0CF5BED5411B15E6B4574B'
}

function Test-KomaruTdlibFile([string] $Path, [string] $Hash) {
    (Test-Path -LiteralPath $Path -PathType Leaf) -and
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $Hash
}

$Destination = [IO.Path]::GetFullPath($Destination)
$missing = @($files.Keys | Where-Object {
    -not (Test-KomaruTdlibFile (Join-Path $Destination $_) $files[$_])
})
if ($missing.Count) {
    $package = 'tdlib.native.win-x64'
    $url = "https://api.nuget.org/v3-flatcontainer/$package/1.8.71/$package.1.8.71.nupkg"
    $archive = [IO.Path]::GetTempFileName()
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive
        if (-not (Test-KomaruTdlibFile $archive '4135DB43A402731A03316FCF3BEC24859B6CD41A9A91AD077762E847F7EF1F9C')) {
            throw 'Unexpected tdlib.native.win-x64 package checksum'
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Directory]::CreateDirectory($Destination) | Out-Null
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            foreach ($name in $missing) {
                $path = Join-Path $Destination $name
                $entry = $zip.GetEntry("runtimes/win-x64/native/$name")
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $path, $true)
                if (-not (Test-KomaruTdlibFile $path $files[$name])) {
                    throw "Unexpected checksum for $name"
                }
            }
        } finally {
            $zip.Dispose()
        }
    } finally {
        Remove-Item -LiteralPath $archive
    }
}
$env:KOMARU_TDJSON = Join-Path $Destination 'tdjson.dll'
Write-Host "TDLib $env:KOMARU_TDJSON"

if (-not $env:TDESKTOP_API_ID -or -not $env:TDESKTOP_API_HASH) {
    $id = $null
    $hash = $null
    if (Test-Path -LiteralPath $CMakeCache -PathType Leaf) {
        foreach ($line in [IO.File]::ReadLines((Resolve-Path -LiteralPath $CMakeCache).Path)) {
            if ($line -cmatch '^TDESKTOP_API_ID:(STRING|UNINITIALIZED)=([1-9][0-9]*)$') {
                $id = $Matches[2]
            }
            if ($line -cmatch '^TDESKTOP_API_HASH:(STRING|UNINITIALIZED)=([A-Fa-f0-9]{32})$') {
                $hash = $Matches[2]
            }
        }
    }
    if ($PromptApi -and (-not $id -or -not $hash)) {
        $id = Read-Host 'TDESKTOP_API_ID'
        $secret = Read-Host 'TDESKTOP_API_HASH' -AsSecureString
        try {
            $hash = [Net.NetworkCredential]::new('', $secret).Password
        } finally {
            $secret.Dispose()
        }
        if ($id -notmatch '^[1-9][0-9]*$' -or $hash -notmatch '^[A-Fa-f0-9]{32}$') {
            throw 'Invalid Telegram API credentials'
        }
    }
    if ($id -and $hash) {
        $env:TDESKTOP_API_ID = $id
        $env:TDESKTOP_API_HASH = $hash
    }
}

param([Parameter(Mandatory)][string]$Package)

$ErrorActionPreference = 'Stop'
$files = Get-ChildItem -LiteralPath $Package -Force -Name | Sort-Object
if (($files -join ',') -cne 'KomaruGram.exe,Updater.exe') {
    throw 'Unexpected package contents'
}

$image = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("$Package/KomaruGram.exe"))
if ($image.Contains('color_text_raster.hlsl') -or !$image.Contains('DXBC')) {
    throw 'The packaged GPUI renderer needs embedded Direct3D shaders'
}
$image = $null

$root = [IO.Directory]::CreateTempSubdirectory('KomaruGram update ').FullName
$install = New-Item -ItemType Directory -Path "$root/client"
$stage = New-Item -ItemType Directory -Path "$install/tupdates/temp" -Force
Copy-Item -LiteralPath "$Package/Updater.exe" -Destination $install
Copy-Item -LiteralPath "$Package/Updater.exe" -Destination "$install/KomaruGram.exe"
Copy-Item -LiteralPath "$Package/KomaruGram.exe" -Destination $stage
New-Item -ItemType File -Path "$stage/ready" | Out-Null
$updater = Start-Process -FilePath "$install/Updater.exe" -WorkingDirectory $install -ArgumentList '-update','-justupdate' -WindowStyle Hidden -PassThru
if (-not $updater.WaitForExit(30000) -or $updater.ExitCode) {
    throw 'Updater failed to apply the staged package'
}
foreach ($file in $files) {
    if ((Get-FileHash -LiteralPath "$Package/$file").Hash -ne (Get-FileHash -LiteralPath "$install/$file").Hash) {
        throw "Installed $file does not match the package"
    }
}
$installed = Get-ChildItem -LiteralPath $install -Force -Name | Sort-Object
if (($installed -join ',') -cne ($files -join ',')) {
    throw 'Updater left staging files in the installation'
}

$profilePath = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = "$root/profile"
    foreach ($check in '--check-ui', '--check-tdlib') {
        $client = Start-Process -FilePath "$install/KomaruGram.exe" -WorkingDirectory $install -ArgumentList $check -WindowStyle Hidden -PassThru
        if (-not $client.WaitForExit(60000) -or $client.ExitCode) {
            throw "Updated client failed $check with exit code $($client.ExitCode)"
        }
    }
    Write-Output 'Verified installed binaries, staging cleanup, GPUI window and TDLib startup.'
} finally {
    $env:LOCALAPPDATA = $profilePath
}
if ([IO.Path]::GetDirectoryName($root) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
    [IO.Path]::GetFileName($root).StartsWith('KomaruGram update ')) {
    Remove-Item -LiteralPath $root -Recurse -Force
}

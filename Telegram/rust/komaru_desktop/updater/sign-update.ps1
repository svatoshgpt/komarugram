param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('^[1-9][0-9]*$')][string]$BuildId,
    [Parameter(Mandatory)][System.Security.Cryptography.RSA]$SigningKey,
    [Parameter(Mandatory)][string]$PublicKey
)

$ErrorActionPreference = 'Stop'
if ($SigningKey.KeySize -lt 2048 -or $SigningKey.KeySize -gt 8192 -or
    [Convert]::ToBase64String($SigningKey.ExportRSAPublicKey()) -cne $PublicKey) {
    throw 'The signing key does not match the pinned RSA public key'
}
$root = (Resolve-Path -LiteralPath $Directory).ProviderPath
$lines = @("svatoshgpt/komarugram", "rust-windows-x64", $BuildId)
foreach ($stem in 'KomaruGram', 'Updater') {
    $file = Get-Item -LiteralPath (Join-Path $root "$stem-$BuildId.exe")
    if ($file.Name -cne "$stem-$BuildId.exe" -or $file.Length -le 0) {
        throw 'Missing update executable'
    }
    $digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $lines += "$($file.Name) $($file.Length) sha256:$digest"
}
$message = [Text.Encoding]::UTF8.GetBytes(($lines -join "`n") + "`n")
$signature = $SigningKey.SignData($message, [Security.Cryptography.HashAlgorithmName]::SHA256,
    [Security.Cryptography.RSASignaturePadding]::Pkcs1)
$path = Join-Path $root "KomaruGram-$BuildId.sig"
$file = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
try {
    $file.Write($signature, 0, $signature.Length)
} finally {
    $file.Dispose()
}

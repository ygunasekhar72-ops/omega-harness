# Development-only release signature tooling.
#
# WARNING: This key is generated locally and has NO maintainer identity.
# It is for verification-tool testing only. It must never be described as
# a production release signing authority. Private key stays outside the repo.
param(
    [Parameter(Mandatory = $true)][ValidateSet('Generate','Sign','Verify')][string]$Action,
    [string]$Manifest = 'dist\manifest.json',
    [string]$Signature = 'dist\manifest.sig',
    [string]$PublicKey = 'docs\release-verify-key.xml'
)

$ErrorActionPreference = 'Stop'
$privatePath = Join-Path $env:TEMP 'omega-dev-release-key.xml'

function Get-PrivateKey {
    if (-not (Test-Path -LiteralPath $privatePath)) { throw "development private key missing: $privatePath" }
    $rsa = [System.Security.Cryptography.RSACryptoServiceProvider]::new(2048)
    $rsa.FromXmlString((Get-Content -LiteralPath $privatePath -Raw))
    return $rsa
}

switch ($Action) {
    'Generate' {
        $rsa = [System.Security.Cryptography.RSACryptoServiceProvider]::new(2048)
        $private = $rsa.ToXmlString($true)
        $public = $rsa.ToXmlString($false)
        Set-Content -LiteralPath $privatePath -Value $private -Encoding UTF8
        $sid = (whoami /user | Select-String 'S-1-5-').Line.Split()[-1]
        icacls $privatePath /inheritance:r /grant "*$sid`:(R,W)" | Out-Null
        if (-not (Test-Path -LiteralPath (Split-Path $PublicKey -Parent))) {
            New-Item -ItemType Directory -Force -Path (Split-Path $PublicKey -Parent) | Out-Null
        }
        Set-Content -LiteralPath $PublicKey -Value $public -Encoding UTF8
        Write-Output "DEV_KEY_GENERATED private=$privatePath public=$PublicKey"
        Write-Output 'DEV_KEY_IS_NOT_A_RELEASE_AUTHORITY'
    }
    'Sign' {
        if (-not (Test-Path -LiteralPath $Manifest)) { throw "manifest missing: $Manifest" }
        $rsa = Get-PrivateKey
        $bytes = [System.IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Manifest))
        $hash = [System.Security.Cryptography.SHA256]::Create().ComputeHash($bytes)
        $sig = $rsa.SignHash($hash, [System.Security.Cryptography.HashAlgorithmName]::SHA256,
            [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
        Set-Content -LiteralPath $Signature -Value ([Convert]::ToBase64String($sig)) -Encoding ASCII
        Write-Output "DEV_SIGNED manifest=$Manifest signature=$Signature"
        Write-Output 'SIGNATURE_IS_DEVELOPMENT_ONLY'
    }
    'Verify' {
        if (-not (Test-Path -LiteralPath $Manifest)) { throw "manifest missing: $Manifest" }
        if (-not (Test-Path -LiteralPath $Signature)) { throw "signature missing: $Signature" }
        if (-not (Test-Path -LiteralPath $PublicKey)) { throw "public key missing: $PublicKey" }
        $rsa = [System.Security.Cryptography.RSACryptoServiceProvider]::new(2048)
        $rsa.FromXmlString((Get-Content -LiteralPath $PublicKey -Raw))
        $bytes = [System.IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Manifest))
        $hash = [System.Security.Cryptography.SHA256]::Create().ComputeHash($bytes)
        $sig = [Convert]::FromBase64String((Get-Content -LiteralPath $Signature -Raw).Trim())
        $ok = $rsa.VerifyHash($hash, $sig, [System.Security.Cryptography.HashAlgorithmName]::SHA256,
            [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
        if (-not $ok) { Write-Error 'DEV_SIGNATURE_INVALID'; exit 1 }
        Write-Output 'DEV_SIGNATURE_VALID (development key only)'
    }
}

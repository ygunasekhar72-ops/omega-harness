# Maintainer release signing.
#
# This is a real signing key, not the development placeholder. Its private half
# is DPAPI-protected for the current Windows user and is never written into the
# repository. The public half is committed as the verification trust root and
# can be handed to third parties.
#
# Signing uses OpenSSL so the artifacts are standard PEM / PSS signatures that
# any independent tool can verify. The script can run, but it cannot make the
# signature mean more than it does: the key is bound to the maintainer's Windows
# account on the maintainer's machine. Publishing the fingerprint is what lets
# someone else tell a genuine release from a fabricated one.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('Init', 'Sign', 'Verify', 'Fingerprint', 'Export')]
    [string]$Action,

    [string]$Manifest = 'dist\manifest.json',
    [string]$Signature = 'dist\manifest.sig',
    [string]$PublicKey = 'docs\maintainer-public-key.pem',
    [string]$KeyDir = (Join-Path $env:LOCALAPPDATA 'OMEGA\signing'),
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security

$openssl = 'C:\Program Files\Git\usr\bin\openssl.exe'
if (-not (Test-Path -LiteralPath $openssl)) {
    $cmd = Get-Command openssl -ErrorAction SilentlyContinue
    if (-not $cmd) { Write-Error 'openssl not found; cannot sign or verify'; exit 1 }
    $openssl = $cmd.Source
}

$privateKeyPath = Join-Path $KeyDir 'maintainer-key.dpapi'

function Invoke-OpenSsl {
    param([string[]]$SslArgs)
    # Windows PowerShell 5.1 turns native stderr into an ErrorRecord, and with
    # $ErrorActionPreference = 'Stop' that aborts a step that actually worked.
    # OpenSSL writes progress dots to stderr, so stderr and the exit code are
    # captured explicitly and only the exit code decides success.
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $errFile = Join-Path $env:TEMP ("omega-ssl-" + [guid]::NewGuid().ToString('N') + ".err")
        $out = & $openssl @SslArgs 2> $errFile
        $code = $LASTEXITCODE
        $err = if (Test-Path -LiteralPath $errFile) { Get-Content -LiteralPath $errFile -Raw } else { '' }
        Remove-Item -LiteralPath $errFile -Force -ErrorAction SilentlyContinue
        return @{ Code = $code; Output = ((@($out) -join "`n") + "`n" + $err).Trim() }
    }
    finally {
        $ErrorActionPreference = $prev
    }
}

function Get-GitHead {
    if (-not (Test-Path -LiteralPath '.git')) { return $null }
    $head = (& git rev-parse HEAD 2>$null)
    if ($LASTEXITCODE -ne 0) { return $null }
    return $head.Trim()
}

# A short-lived plaintext key on disk is the one weak moment in this design.
# It is created in the user's temp directory, used, and removed in a finally
# block so it does not survive an error path.
function With-PrivateKeyPem {
    param([scriptblock]$Body)
    if (-not (Test-Path -LiteralPath $privateKeyPath)) {
        throw "maintainer private key not found: $privateKeyPath (run: -Action Init)"
    }
    $wrapped = [System.IO.File]::ReadAllBytes($privateKeyPath)
    $plain = [System.Security.Cryptography.ProtectedData]::Unprotect(
        $wrapped, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser)
    $tmp = Join-Path $env:TEMP ("omega-signing-" + [guid]::NewGuid().ToString('N') + ".pem")
    try {
        [System.IO.File]::WriteAllBytes($tmp, $plain)
        & $Body $tmp
    }
    finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
        [Array]::Clear($plain, 0, $plain.Length)
    }
}

function Get-Fingerprint {
    $r = Invoke-OpenSsl @('pkey', '-in', $PublicKey, '-pubin', '-outform', 'DER')
    if ($r.Code -ne 0) { throw "openssl pkey failed: $($r.Output)" }
    return $r.Output
}

switch ($Action) {
    'Init' {
        if ((Test-Path -LiteralPath $privateKeyPath) -and -not $Force) {
            Write-Error 'Refusing to overwrite the existing maintainer key. Use -Force only if you intend to invalidate every earlier signature.'
            exit 1
        }
        New-Item -ItemType Directory -Force -Path $KeyDir | Out-Null
        $parent = Split-Path -Parent $PublicKey
        if ($parent -and -not (Test-Path -LiteralPath $parent)) {
            New-Item -ItemType Directory -Force -Path $parent | Out-Null
        }

        $tmpKey = Join-Path $env:TEMP ("omega-keygen-" + [guid]::NewGuid().ToString('N') + ".pem")
        try {
            # RSA-4096. No passphrase is stored anywhere: the private key is
            # wrapped with DPAPI, which is bound to this Windows account.
            $gen = Invoke-OpenSsl @('genpkey', '-algorithm', 'RSA',
                '-pkeyopt', 'rsa_keygen_bits:4096', '-out', $tmpKey)
            if ($gen.Code -ne 0) { Write-Error "openssl genpkey failed: $($gen.Output)"; exit 1 }

            $pubRes = Invoke-OpenSsl @('pkey', '-in', $tmpKey, '-pubout')
            if ($pubRes.Code -ne 0) { Write-Error "openssl pkey failed: $($pubRes.Output)"; exit 1 }
            [System.IO.File]::WriteAllText((Join-Path (Get-Location) $PublicKey), ($pubRes.Output + "`n"),
                [System.Text.UTF8Encoding]::new($false))

            $plain = [System.IO.File]::ReadAllBytes($tmpKey)
            $wrapped = [System.Security.Cryptography.ProtectedData]::Protect(
                $plain, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser)
            [System.IO.File]::WriteAllBytes($privateKeyPath, $wrapped)
            [Array]::Clear($plain, 0, $plain.Length)
        }
        finally {
            if (Test-Path -LiteralPath $tmpKey) { Remove-Item -LiteralPath $tmpKey -Force -ErrorAction SilentlyContinue }
        }

        # Restrict the blob to this account. DPAPI already binds decryption to
        # this Windows user; the ACL removes inherited and explicit access so
        # no other interactive account can even read the ciphertext.
        $sid = (whoami /user | Select-String 'S-1-5-').Line.Split()[-1]
        $prev = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & icacls $privateKeyPath /inheritance:r /grant:r "*$sid`:(R,W)" 2>&1 | Out-Null
            # Clear everything that is not this user, including Administrators,
            # SYSTEM and any sandbox groups that were granted explicit rights.
            $keep = (whoami).Split('\')[-1]
            foreach ($ace in (Get-Acl $privateKeyPath).Access) {
                if ($ace.IdentityReference -notlike "*$keep") {
                    & icacls $privateKeyPath /remove:g "$($ace.IdentityReference)" 2>&1 | Out-Null
                }
            }
            Write-Output "ACL_OWNER_ONLY=$(@((Get-Acl $privateKeyPath).Access).Count) entry"
        }
        finally { $ErrorActionPreference = $prev }

        $print = $null
        $derFile = Join-Path $env:TEMP ("omega-fp-" + [guid]::NewGuid().ToString('N') + ".der")
        try {
            $d = Invoke-OpenSsl @('pkey', '-pubin', '-in', (Join-Path (Get-Location) $PublicKey), '-outform', 'DER', '-out', $derFile)
            if ($d.Code -ne 0) { throw "openssl pkey failed: $($d.Output)" }
            $print = [System.Security.Cryptography.SHA256]::Create().ComputeHash(
                [System.IO.File]::ReadAllBytes($derFile))
        }
        finally {
            if (Test-Path -LiteralPath $derFile) { Remove-Item -LiteralPath $derFile -Force -ErrorAction SilentlyContinue }
        }
        $hex = (($print | ForEach-Object { $_.ToString('x2') }) -join '')
        $formatted = (($hex -split '(..)' | Where-Object { $_ }) -join ':').ToUpperInvariant()

        Write-Output 'MAINTAINER_KEY_CREATED'
        Write-Output "PRIVATE_KEY=$privateKeyPath (DPAPI, current user only)"
        Write-Output "PUBLIC_KEY=$PublicKey"
        Write-Output 'ALGORITHM=RSA-4096 / SHA-256 / PSS'
        Write-Output "FINGERPRINT_SHA256=$formatted"
        Write-Output 'PUBLISH_THIS_FINGERPRINT so third parties can confirm a release is yours'
    }

    'Fingerprint' {
        if (-not (Test-Path -LiteralPath $PublicKey)) { throw "public key missing: $PublicKey" }
        $der = Join-Path $env:TEMP ("omega-spki-" + [guid]::NewGuid().ToString('N') + ".der")
        try {
            $r = Invoke-OpenSsl @('pkey', '-pubin', '-in', (Join-Path (Get-Location) $PublicKey), '-outform', 'DER', '-out', $der)
            if ($r.Code -ne 0) { throw "openssl pkey failed: $($r.Output)" }
            $digest = [System.Security.Cryptography.SHA256]::Create().ComputeHash(
                [System.IO.File]::ReadAllBytes($der))
        }
        finally {
            if (Test-Path -LiteralPath $der) { Remove-Item -LiteralPath $der -Force -ErrorAction SilentlyContinue }
        }
        $hex = (($digest | ForEach-Object { $_.ToString('x2') }) -join '')
        $formatted = (($hex -split '(..)' | Where-Object { $_ }) -join ':').ToUpperInvariant()
        Write-Output "FINGERPRINT_SHA256=$formatted"
        Write-Output "PUBLIC_KEY=$PublicKey"
    }

    'Sign' {
        if (-not (Test-Path -LiteralPath $Manifest)) { throw "manifest missing: $Manifest" }

        # Bind the signature to an exact commit. Without this a signature says
        # "these bytes" but not "this source".
        $head = Get-GitHead
        if (-not $head) {
            Write-Error 'Refusing to sign: not a git repository, so the source commit cannot be bound.'
            exit 1
        }
        $data = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
        if ($data.source_commit -ne $head) {
            Write-Error "Refusing to sign: manifest source_commit ($($data.source_commit)) does not match HEAD ($head). Regenerate the manifest first."
            exit 1
        }

        $sigPath = Join-Path (Get-Location) $Signature
        With-PrivateKeyPem {
            param($key)
            $r = Invoke-OpenSsl @('dgst', '-sha256', '-sign', $key,
                '-sigopt', 'rsa_padding_mode:pss', '-sigopt', 'rsa_pss_saltlen:32',
                '-out', $sigPath, (Join-Path (Get-Location) $Manifest))
            if ($r.Code -ne 0) { Write-Error "openssl dgst failed: $($r.Output)"; exit 1 }
        }

        Write-Output "SIGNED manifest=$Manifest signature=$Signature"
        Write-Output "SOURCE_COMMIT=$head"
        Write-Output 'SIGNATURE_ALGORITHM=RSA-4096/SHA-256/PSS'
        & $PSCommandPath -Action Fingerprint -PublicKey $PublicKey
    }

    'Verify' {
        if (-not (Test-Path -LiteralPath $Manifest)) { throw "manifest missing: $Manifest" }
        if (-not (Test-Path -LiteralPath $Signature)) {
            Write-Error 'MAINTAINER_SIGNATURE_MISSING sign with: -Action Sign'
            exit 1
        }
        if (-not (Test-Path -LiteralPath $PublicKey)) { throw "public key missing: $PublicKey" }

        $r = Invoke-OpenSsl @('dgst', '-sha256', '-verify', $PublicKey,
            '-signature', $Signature,
            '-sigopt', 'rsa_padding_mode:pss', '-sigopt', 'rsa_pss_saltlen:32',
            (Join-Path (Get-Location) $Manifest))
        if ($r.Code -ne 0) {
            Write-Error "MAINTAINER_SIGNATURE_INVALID $($r.Output)"
            exit 1
        }

        $data = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
        $head = Get-GitHead
        if ($head -and $data.source_commit -ne $head) {
            Write-Output "WARNING this manifest was signed for commit $($data.source_commit), working tree is at $head"
        }
        Write-Output "MAINTAINER_SIGNATURE_VALID commit=$($data.source_commit)"
        & $PSCommandPath -Action Fingerprint -PublicKey $PublicKey
    }

    'Export' {
        if (-not (Test-Path -LiteralPath $PublicKey)) { throw "public key missing: $PublicKey" }
        $out = Join-Path (Get-Location) 'dist\trust-root.pem'
        New-Item -ItemType Directory -Force -Path (Split-Path $out -Parent) | Out-Null
        Copy-Item -LiteralPath $PublicKey -Destination $out -Force
        Write-Output "EXPORTED=$out"
        & $PSCommandPath -Action Fingerprint -PublicKey $PublicKey
    }
}

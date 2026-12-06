# Stores a provider API key for live checks without exposing it.
#
# The key is read from a masked prompt, never from a command-line argument, and
# is never printed. It is written to %TEMP%\omega-key.txt with an ACL granting
# access to the current account only, which is the convention that
# scripts/live_agent_test.ps1 and scripts/local_ui_server.py already read.
#
# Deliberately not supported: passing the key as a parameter. A key in a command
# line is visible to every process on the machine via the process list, and ends
# up in shell history.
param(
    [ValidateSet('Set', 'Status', 'Clear')]
    [string]$Action = 'Status',
    [ValidateSet('nvidia', 'openai', 'anthropic', 'other')]
    [string]$Provider = 'nvidia',
    # Non-interactive intake: read the key from a file the maintainer creates.
    # The file is removed after a successful store. Use this when running from a
    # harness or CI where no console is attached.
    [string]$FromFile
)

$ErrorActionPreference = 'Stop'
$keyFile = Join-Path $env:TEMP 'omega-key.txt'

function Get-KeyPreview([string]$key) {
    if ($key.Length -le 12) { return ('*' * $key.Length) + ' (len=' + $key.Length + ')' }
    return $key.Substring(0, 6) + ('*' * 8) + $key.Substring($key.Length - 4) + ' (len=' + $key.Length + ')'
}

function Protect-KeyFile([string]$path) {
    $sid = (whoami /user | Select-String 'S-1-5-').Line.Split()[-1]
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & icacls $path /inheritance:r /grant:r "*$sid`:(R,W)" 2>&1 | Out-Null
        $keep = (whoami).Split('\')[-1]
        foreach ($ace in (Get-Acl $path).Access) {
            if ($ace.IdentityReference -notlike "*$keep") {
                & icacls $path /remove:g "$($ace.IdentityReference)" 2>&1 | Out-Null
            }
        }
    }
    finally { $ErrorActionPreference = $prev }
}

switch ($Action) {
    'Status' {
        if (-not (Test-Path -LiteralPath $keyFile)) {
            Write-Output 'KEY_FILE=absent'
            Write-Output "PATH=$keyFile"
            Write-Output 'Live provider checks will use the deterministic fixture path.'
            Write-Output 'Run with -Action Set to add a key (masked prompt, nothing printed).'
            exit 0
        }
        $key = (Get-Content -LiteralPath $keyFile -Raw).Trim()
        Write-Output 'KEY_FILE=present'
        Write-Output "PATH=$keyFile"
        Write-Output "PREVIEW=$(Get-KeyPreview $key)"
        $aces = @((Get-Acl $keyFile).Access).Count
        Write-Output "ACL_ENTRIES=$aces"
        if ($aces -eq 1) { Write-Output 'ACL=CURRENT_USER_ONLY' } else { Write-Output 'ACL=WIDER_THAN_EXPECTED' }
    }

    'Set' {
        Write-Output "Provider: $Provider"

        if ($FromFile) {
            if (-not (Test-Path -LiteralPath $FromFile)) { Write-Error "key file not found: $FromFile"; exit 1 }
            $key = (Get-Content -LiteralPath $FromFile -Raw).Trim()
            Write-Output "SOURCE=file $FromFile"
        }
        else {
            # Read-Host -AsSecureString blocks forever when no console is
            # attached, which would hang an automated caller, so refuse early.
            if ([Console]::IsInputRedirected) {
                Write-Error 'No console for a masked prompt. Create a file containing only the key and pass -FromFile <path>.'
                exit 1
            }
            Write-Output 'Paste the key at the masked prompt. It is not echoed and is not logged.'
            $secure = Read-Host -Prompt 'API key' -AsSecureString
            $bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
            try {
                $key = [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
            }
            finally {
                [System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
            }
            Write-Output 'SOURCE=prompt'
        }

        if ([string]::IsNullOrWhiteSpace($key)) { Write-Error 'No key entered.'; exit 1 }
        $key = $key.Trim()
        if ($key.Length -lt 20) { Write-Error 'Key looks too short to be valid; nothing written.'; exit 1 }
        if ($key -match '\s') { Write-Error 'Key contains whitespace; copy it again without line breaks.'; exit 1 }

        if (Test-Path -LiteralPath $keyFile) { Remove-Item -LiteralPath $keyFile -Force }
        [System.IO.File]::WriteAllText($keyFile, $key, [System.Text.UTF8Encoding]::new($false))
        Protect-KeyFile $keyFile

        # Remove the handoff file so the plaintext key does not linger on disk.
        if ($FromFile -and (Test-Path -LiteralPath $FromFile)) {
            Remove-Item -LiteralPath $FromFile -Force -ErrorAction SilentlyContinue
            Write-Output 'HANDOFF_FILE_REMOVED'
        }

        Write-Output 'KEY_STORED'
        Write-Output "PATH=$keyFile"
        Write-Output "PREVIEW=$(Get-KeyPreview $key)"
        Write-Output "ACL_ENTRIES=$(@((Get-Acl $keyFile).Access).Count)"
        Write-Output 'The key is not in the repository and is never printed in full.'
    }

    'Clear' {
        if (Test-Path -LiteralPath $keyFile) {
            Remove-Item -LiteralPath $keyFile -Force
            Write-Output 'KEY_CLEARED'
        }
        else { Write-Output 'KEY_ALREADY_ABSENT' }
    }
}

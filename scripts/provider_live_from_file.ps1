# Runs the live provider check using a credential read from a local file.
# The credential is never echoed, logged, or passed on the command line.
param(
    [Parameter(Mandatory = $true)][string]$KeyFile,
    [Parameter(Mandatory = $true)][ValidateSet('openai', 'anthropic')][string]$Provider,
    [Parameter(Mandatory = $true)][string]$BaseUrl,
    [Parameter(Mandatory = $true)][string]$Model,
    [string]$Prompt = 'Reply with OK',
    [string]$Cli = 'target\release\omega-cli.exe'
)

$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $KeyFile)) {
    throw 'key file not found'
}

$env:OMEGA_PROVIDER_KEY = (Get-Content -LiteralPath $KeyFile -Raw).Trim()
try {
    & $Cli provider-live --provider $Provider --base-url $BaseUrl --model $Model --prompt $Prompt
}
finally {
    Remove-Item Env:\OMEGA_PROVIDER_KEY -ErrorAction SilentlyContinue
}

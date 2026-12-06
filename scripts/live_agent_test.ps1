# End-to-end live agent test. Runs the real agent loop through the provider
# gateway using the local user-only credential file. Never prints the key.
param(
    [string]$BaseUrl = 'https://integrate.api.nvidia.com/v1',
    [string]$Model = 'stepfun-ai/step-5-preview',
    [string]$Task = 'Reply with the single word OK. Do not use tools.',
    [switch]$WithTools,
    [int]$MaxTurns = 3,
    [string]$Mode = 'development'
)

$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP ('omega-live-' + [guid]::NewGuid().ToString('N'))
$workspace = Join-Path $root 'workspace'
New-Item -ItemType Directory -Force -Path $workspace | Out-Null
Set-Content -LiteralPath (Join-Path $workspace 'notes.txt') -Value 'original'

$policy = @{
    version                = 1
    allowed_executables    = @()
    allowed_workspace_roots = @($workspace)
    allowed_tool_ids       = @('file.read', 'file.hash', 'file.write')
    allow_agent_requests   = $true
} | ConvertTo-Json
$policyPath = Join-Path $root 'policy.json'
Set-Content -LiteralPath $policyPath -Value $policy
$db = Join-Path $root 'state.db'
$keyFile = Join-Path $env:TEMP 'omega-key.txt'

$env:OMEGA_PROVIDER_KEY = (Get-Content -LiteralPath $keyFile -Raw).Trim()
try {
    $cliArgs = @(
        'agent-live',
        '--workspace', $workspace,
        '--policy', $policyPath,
        '--db', $db,
        '--base-url', $BaseUrl,
        '--model', $Model,
        '--task', $Task,
        '--max-turns', "$MaxTurns",
        '--mode', $Mode
    )
    if ($WithTools) {
        $cliArgs += @('--tool-calling-source', 'user_declared')
    }
    & 'target\release\omega-cli.exe' @cliArgs
    Write-Output "LIVE_AGENT_EXIT=$LASTEXITCODE"
}
finally {
    Remove-Item Env:\OMEGA_PROVIDER_KEY -ErrorAction SilentlyContinue
}
Write-Output "WORKSPACE=$workspace"
Write-Output "DB=$db"

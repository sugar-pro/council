# Starts the council on this computer. Keys are asked for each time and never saved.
Set-Location $PSScriptRoot
if (-not (Test-Path council.toml)) {
    Copy-Item council.example.toml council.toml
    Write-Host "First run: council.toml was created."
    Write-Host "Put your provider address, model names and prices in it, save, then run again."
    notepad council.toml
    exit
}
$names = Select-String -Path council.toml -Pattern '^\s*api_key_env\s*=\s*"([A-Z0-9_]+)"' |
    ForEach-Object { $_.Matches[0].Groups[1].Value } | Sort-Object -Unique
foreach ($name in $names) {
    if (-not [Environment]::GetEnvironmentVariable($name)) {
        $secret = Read-Host "Paste the key for $name (hidden), then Enter" -AsSecureString
        $plain = [Net.NetworkCredential]::new('', $secret).Password.Trim()
        [Environment]::SetEnvironmentVariable($name, $plain, 'Process')
    }
}
Write-Host "The page opens in your browser. Keep this window open. Close it to stop."
& .\council-app.exe serve --open

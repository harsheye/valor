$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $env:PATH = (Join-Path $PSScriptRoot 'libmpv') + ';' + $env:PATH
    $releaseExe = Join-Path $PSScriptRoot 'target/release/valor-app.exe'
    $running = Get-Process -Name 'valor-app' -ErrorAction SilentlyContinue | Where-Object Path -EQ $releaseExe
    if ($running) {
        Write-Host 'Close the running Valor window and quit Valor from the tray to launch the updated build.'
        $running | Wait-Process
    }
    cargo run --release --locked -p valor-app --bin valor-app -- @args
    $code = $LASTEXITCODE
} finally {
    Pop-Location
}
exit $code

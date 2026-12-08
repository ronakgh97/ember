# simple script to build and publish the ember binary to cloudflare r2

$ErrorActionPreference = "Stop"

$AccountId  = $env:CLOUDFLARE_ACCOUNT_ID
$ApiToken   = $env:CLOUDFLARE_API_TOKEN
$BucketName = "ember"
$Executable = "ember.exe"
$RemoteBase = "https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev"

if (-not $AccountId -or -not $ApiToken) {
    throw "CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN is not set"
}

Write-Host "building..."
cargo build --bin ember --release
if ($LASTEXITCODE -ne 0) { throw "build failed" }

$binaryPath = "target\x86_64-pc-windows-msvc\release\$Executable"
if (-not (Test-Path $binaryPath)) {
    throw "binary not found at $binaryPath"
}

Write-Host "hashing..."
$hash = (Get-FileHash $binaryPath -Algorithm SHA256).Hash

$hashFile = "ember.sha256"
[System.IO.File]::WriteAllText((Join-Path $PWD $hashFile), $hash)

$baseUri = "https://api.cloudflare.com/client/v4/accounts/$AccountId/r2/buckets/$BucketName/objects"
$headers = @{
    Authorization  = "Bearer $ApiToken"
    "Content-Type" = "application/octet-stream"
}

Write-Host "uploading $Executable to R2..."
Invoke-RestMethod -Method Put -Uri "$baseUri/$Executable" `
    -Headers $headers -InFile $binaryPath | Out-Null

Write-Host "uploading $hashFile to R2..."
Invoke-RestMethod -Method Put -Uri "$baseUri/$hashFile" `
    -Headers $headers -InFile $hashFile | Out-Null

Write-Host "published"
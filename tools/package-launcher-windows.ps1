param(
  [switch]$Installer,
  [switch]$Release,
  [switch]$Dev,
  [switch]$V3,
  [switch]$Pgo,
  [ValidateSet("stable", "experimental")]
  [string]$Channel = "stable"
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root ".local\launcher-windows"
$config = Get-Content (Join-Path $root "crates\mako-launcher\tauri.conf.json") -Raw | ConvertFrom-Json
$version = $config.version
switch ($env:PROCESSOR_ARCHITECTURE) {
  "ARM64" { $winFileArch = "windows-arm64"; $winPlatform = "windows-aarch64" }
  "AMD64" { $winFileArch = "windows-x64"; $winPlatform = "windows-x86_64" }
  default { throw "Unsupported Windows architecture: $($env:PROCESSOR_ARCHITECTURE)" }
}
$name = "MakoClient-$version-$winFileArch"
$keyDir = Join-Path $env:USERPROFILE ".mako"
$buildArgs = @("build", "--release", "-p", "mako-client", "-p", "mako-launcher")
$devConfig = $null

if ($Dev) {
  if ($Release) { throw "-Dev cannot be combined with -Release: Dev builds are never published." }
  $name = "MakoClient-Dev-$version-$winFileArch"
  $buildArgs += @("--features", "mako-client/dev,mako-launcher/dev")
  $devWindows = @($config.app.windows | ForEach-Object { $_.title = "Mako Launcher Dev"; $_ })
  $devConfig = @{ productName = "Mako Launcher Dev"; identifier = "eu.makomc.launcher.dev"; app = @{ windows = $devWindows } }
  $previousTauriConfig = $env:TAURI_CONFIG
  $env:TAURI_CONFIG = $devConfig | ConvertTo-Json -Depth 6 -Compress
  foreach ($variable in @("MAKO_UPDATE_ENDPOINT", "MAKO_UPDATE_PUBKEY", "TAURI_SIGNING_PRIVATE_KEY")) {
    [Environment]::SetEnvironmentVariable($variable, $null)
  }
}

if ($Release) {
  $Installer = $true
  if (-not $env:MAKO_UPDATE_ENDPOINT) {
    $env:MAKO_UPDATE_ENDPOINT = "https://updates.makoclient.com/{channel}/latest.json?target={{target}}&arch={{arch}}&current_version={{current_version}}"
  }
  if (-not $env:MAKO_UPDATE_PUBKEY -and (Test-Path (Join-Path $keyDir "mako-update.key.pub"))) {
    $env:MAKO_UPDATE_PUBKEY = (Get-Content (Join-Path $keyDir "mako-update.key.pub") -Raw).Trim()
  }
  if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and (Test-Path (Join-Path $keyDir "mako-update.key"))) {
    $env:TAURI_SIGNING_PRIVATE_KEY = Join-Path $keyDir "mako-update.key"
  }
  foreach ($variable in @("TAURI_SIGNING_PRIVATE_KEY", "MAKO_UPDATE_ENDPOINT", "MAKO_UPDATE_PUBKEY")) {
    if (-not [Environment]::GetEnvironmentVariable($variable)) { throw "$variable is not set and no key was found in $keyDir." }
  }
  if ($null -eq $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "" }
}

function Invoke-Checked {
  param([string]$File, [string[]]$Arguments)
  & $File @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$File $($Arguments -join ' ') failed with exit code $LASTEXITCODE" }
}

# The build scripts of all dependencies run during the builds and must not see the signing key. Only the signing
# command gets it.
$signingKey = $env:TAURI_SIGNING_PRIVATE_KEY
$signingPassword = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD

function Hide-SigningKey {
  $env:TAURI_SIGNING_PRIVATE_KEY = $null
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $null
}

function Invoke-Sign {
  param([string]$File, [string[]]$Options = @())
  $arguments = @("tauri", "signer", "sign") + $Options
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $signingPassword
  if ([IO.File]::Exists($signingKey)) {
    $arguments += @("--private-key-path", $signingKey)
  } else {
    $env:TAURI_SIGNING_PRIVATE_KEY = $signingKey
  }
  try { Invoke-Checked cargo ($arguments + $File) }
  finally { Hide-SigningKey }
}

Hide-SigningKey
Push-Location $root
try {
  $metadata = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
  if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
  $target = $metadata.target_directory
  Invoke-Checked cargo $buildArgs
  $buildDir = Join-Path $target "release"
  $clientBinaries = @{ "mako-client.exe" = (Join-Path $buildDir "mako-client.exe") }

  if ($V3 -or $Pgo) {
    if ($V3 -and $winFileArch -ne "windows-x64") { throw "-V3 only works on x64." }
    $fastDir = Join-Path $out "client-fast"
    if (Test-Path $fastDir) { Remove-Item $fastDir -Recurse -Force }
    $fastArgs = @((Join-Path $root "tools\build-client-fast.py"), "--out", $fastDir)
    if ($V3) { $fastArgs += "--v3" }
    if ($Pgo) { $fastArgs += "--pgo" }
    if ($Dev) { $fastArgs += @("--features", "mako-client/dev") }
    Invoke-Checked python $fastArgs
    foreach ($file in Get-ChildItem $fastDir -File) { $clientBinaries[$file.Name] = $file.FullName }
  }

  $stage = Join-Path $out $name
  $zip = Join-Path $out "$name.zip"
  if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
  New-Item -ItemType Directory -Force $stage | Out-Null
  Copy-Item (Join-Path $buildDir "mako-launcher.exe") $stage
  foreach ($entry in $clientBinaries.GetEnumerator()) { Copy-Item $entry.Value (Join-Path $stage $entry.Key) }
  $loader = Join-Path $buildDir "WebView2Loader.dll"
  if (Test-Path $loader) { Copy-Item $loader $stage }
  Copy-Item (Join-Path $root "THIRD_PARTY_NOTICES.md") $stage

  $objdump = Get-Command objdump -ErrorAction SilentlyContinue
  if ($objdump) {
    $system32 = Join-Path $env:SystemRoot "System32"
    foreach ($binary in @("mako-launcher.exe") + @($clientBinaries.Keys)) {
      $imports = & $objdump.Source -p (Join-Path $stage $binary) |
        Select-String "DLL Name: (.+)" | ForEach-Object { $_.Matches[0].Groups[1].Value.Trim() }
      foreach ($dll in $imports | Sort-Object -Unique) {
        $known = $dll -like "api-ms-win-*" -or (Test-Path (Join-Path $system32 $dll)) -or (Test-Path (Join-Path $stage $dll))
        if (-not $known) { throw "$binary depends on $dll, which is neither part of Windows nor in the package." }
      }
    }
  }

  if (Test-Path $zip) { Remove-Item $zip -Force }
  Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
  Write-Host "Portable folder: $stage"
  Write-Host "Portable zip: $zip"

  if ($Installer) {
    if (-not (Get-Command cargo-tauri -ErrorAction SilentlyContinue)) {
      throw "Install the Tauri CLI first: cargo install tauri-cli --version ^2 --locked"
    }
    $resources = @{}
    foreach ($entry in $clientBinaries.GetEnumerator()) { $resources[$entry.Value.Replace("\", "/")] = $entry.Key }
    $override = Join-Path $out "tauri.windows.json"
    $bundle = @{
      active = $true
      targets = @("nsis")
      resources = $resources
    }
    $config = @{ bundle = $bundle }
    if ($Dev) {
      foreach ($key in $devConfig.Keys) { $config[$key] = $devConfig[$key] }
    }
    if ($Release) { $config.plugins = @{ updater = @{ pubkey = $env:MAKO_UPDATE_PUBKEY; requireSignedVersion = $true } } }
    $config | ConvertTo-Json -Depth 6 | Set-Content $override -Encoding utf8
    $crate = Join-Path $root "crates\mako-launcher"
    $manifest = Join-Path $crate "Cargo.toml"
    $manifestText = [IO.File]::ReadAllText($manifest)
    Push-Location $crate
    try {
      $tauriArgs = @("tauri", "build", "--bundles", "nsis", "--config", $override)
      if ($Dev) { $tauriArgs += @("--features", "dev") }
      Invoke-Checked cargo $tauriArgs
    } finally {
      Pop-Location
      [IO.File]::WriteAllText($manifest, $manifestText)
    }
    $setup = Get-ChildItem (Join-Path $buildDir "bundle\nsis") -Filter "*-setup.exe" |
      Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($Release) {
      $signature = "$($setup.FullName).sig"
      if (Test-Path -LiteralPath $signature) { Remove-Item -LiteralPath $signature -Force }
      Invoke-Sign $setup.FullName @("--app-version", $version)
      if (-not (Test-Path -LiteralPath $signature)) { throw "Signing did not write $signature" }
    }
    $installerPath = Join-Path $out "$name-setup.exe"
    Copy-Item $setup.FullName $installerPath -Force
    Write-Host "Installer: $installerPath"

    if ($Release) {
      $releaseDir = Join-Path $root ".local\release\$Channel\$version"
      New-Item -ItemType Directory -Force $releaseDir | Out-Null
      $updateName = "$name-setup.exe"
      Copy-Item $installerPath (Join-Path $releaseDir $updateName) -Force
      Copy-Item "$($setup.FullName).sig" (Join-Path $releaseDir "$updateName.sig") -Force
      Copy-Item $zip $releaseDir -Force
      $hashes = Get-ChildItem $releaseDir -File | Where-Object { $_.Extension -in @(".exe", ".zip") } |
        ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" }
      Set-Content (Join-Path $releaseDir "SHA256SUMS-windows") $hashes -Encoding ascii
      $channelEndpoint = $env:MAKO_UPDATE_ENDPOINT.Replace("{channel}", $Channel)
      $manifestArgs = @((Join-Path $root "tools\release-manifest.mjs"), "--version", $version,
        "--endpoint", $channelEndpoint, "--out", $releaseDir,
        "--artifact", (Join-Path $releaseDir $updateName),
        "--platform", $winPlatform, "--platform", "$winPlatform-nsis")
      $installed = @{ "mako-launcher.exe" = (Join-Path $buildDir "mako-launcher.exe") }
      foreach ($entry in $clientBinaries.GetEnumerator()) { $installed[$entry.Key] = $entry.Value }
      if ($installed.Values | Where-Object { (Get-Item $_).Length -gt 25MB }) {
        Write-Host "A program file is larger than 25 MiB; this release has no delta update."
      } else {
        $fileArgs = @((Join-Path $root "tools\release-files.mjs"), "--version", $version,
          "--target", $winPlatform, "--out", $releaseDir, "--nsis-main", "mako-launcher.exe")
        foreach ($entry in $installed.GetEnumerator()) { $fileArgs += @("--file", "$($entry.Key)=$($entry.Value)") }
        Invoke-Checked node $fileArgs
        $fileList = Join-Path $releaseDir "files-$winPlatform.json"
        Invoke-Sign $fileList
        $manifestArgs += @("--files", $fileList)
      }
      Invoke-Checked node $manifestArgs
      Write-Host ""
      Write-Host "Release folder: $releaseDir"
      Write-Host "Publish it: tools\publish-updates.ps1 -Channel $Channel -Version $version"
    }
  }
} finally {
  Pop-Location
  $env:TAURI_SIGNING_PRIVATE_KEY = $signingKey
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $signingPassword
  if ($Dev) { $env:TAURI_CONFIG = $previousTauriConfig }
}

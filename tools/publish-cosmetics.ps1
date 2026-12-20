param(
  [Parameter(Mandatory = $true, ParameterSetName = "Publish", Position = 0)]
  [string]$Folder,
  [Parameter(Mandatory = $true, ParameterSetName = "Remove")]
  [string]$Remove,
  [Parameter(Mandatory = $true, ParameterSetName = "Collection")]
  [string]$Collection,
  [Parameter(Mandatory = $true, ParameterSetName = "RemoveCollection")]
  [string]$RemoveCollection,
  [Parameter(Mandatory = $true, ParameterSetName = "Creator")]
  [string]$Creator,
  [Parameter(Mandatory = $true, ParameterSetName = "RemoveCreator")]
  [string]$RemoveCreator,
  [int]$FrameMs,
  [switch]$DryRun,
  [string]$Bucket = "mako-cosmetics",
  [string]$BaseUrl = "https://updates.makoclient.com"
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$MaxTextureBytes = 64KB
$MaxHdBytes = 8MB
$MaxHdFrames = 256
$FrontWidth = 150
$FrontHeight = 240
$MaxFrameMs = 10000
$MaxCapes = 256
$MaxModelBytes = 256KB
$MaxModelTextureSide = 64
$MaxBones = 64
$MaxCubes = 256
$ModelCategories = @("hat")
$Attaches = @("head", "body", "back", "left_shoulder", "right_shoulder", "waist", "feet")
$MaxCollections = 128
$MaxCreators = 256
$MaxBannerBytes = 1MB
$MaxAvatarBytes = 256KB
$MaxCatalogBytes = 1MB
$MaxPrice = 1000000
$LinkHosts = @{
  youtube = @("youtube.com", "www.youtube.com", "m.youtube.com", "youtu.be")
  tiktok = @("tiktok.com", "www.tiktok.com")
  twitch = @("twitch.tv", "www.twitch.tv")
  discord = @("discord.gg", "discord.com", "www.discord.com")
}

$root = Split-Path $PSScriptRoot -Parent
$work = Join-Path $root ".local\cosmetics"
New-Item -ItemType Directory -Force $work | Out-Null

function Invoke-Wrangler {
  param([string[]]$Arguments)
  & npx --yes wrangler@4 @Arguments
  if ($LASTEXITCODE -ne 0) { throw "wrangler $($Arguments -join ' ') failed with exit code $LASTEXITCODE" }
}

function Test-Item {
  param([string]$Item)
  return $Item -cmatch "^[a-z0-9_]{1,64}$" -and $Item -ne "beta" -and $Item -ne "none"
}

function Test-Text {
  param([string]$Name, [AllowEmptyString()][string]$Text, [int]$Max)
  if ($Text.Length -gt $Max) { throw "$Name is longer than $Max characters." }
  if ($Text -match "\p{Cc}") { throw "$Name contains a control character." }
}

function Test-Id {
  param([string]$Name, [string]$Id, [int]$Max = 64)
  if ($Id -cnotmatch "^[a-z0-9_]{1,$Max}$") { throw "$Name '$Id' must be 1 to $Max characters of a-z, 0-9 and _." }
}

function Get-Date10 {
  param([string]$Name, $Value)
  if ($null -eq $Value -or $Value -eq "") { return $null }
  $text = [string]$Value
  $parsed = [datetime]::MinValue
  if ($text -cnotmatch "^\d{4}-\d{2}-\d{2}$" -or -not [datetime]::TryParseExact($text, "yyyy-MM-dd", [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::None, [ref]$parsed)) {
    throw "$Name '$text' must be a date like 2026-12-04."
  }
  return $text
}

function Get-IdList {
  param([string]$Name, $Values)
  $list = @($Values | Where-Object { $null -ne $_ } | ForEach-Object { [string]$_ })
  foreach ($id in $list) { Test-Id $Name $id }
  if ($list.Count -gt 256) { throw "$Name has more than 256 entries." }
  return , $list
}

function Get-Links {
  param($Links)
  $out = [ordered]@{}
  if ($null -eq $Links) { return $out }
  foreach ($property in $Links.PSObject.Properties) {
    $kind = $property.Name
    $url = [string]$property.Value
    if (-not $url) { continue }
    if (-not $LinkHosts.ContainsKey($kind)) { throw "links.$kind is not one of: $($LinkHosts.Keys -join ', ')." }
    $parsed = $null
    if (-not [Uri]::TryCreate($url, [UriKind]::Absolute, [ref]$parsed) -or $parsed.Scheme -ne "https" -or $parsed.UserInfo -or -not $parsed.IsDefaultPort -or $LinkHosts[$kind] -notcontains $parsed.Host -or $url.Length -gt 200) {
      throw "links.$kind '$url' must be an https link on $($LinkHosts[$kind] -join ' or '), at most 200 characters."
    }
    $out[$kind] = $url
  }
  return $out
}

function Get-Sha256 {
  param([string]$Path)
  return (Get-FileHash -Algorithm SHA256 $Path).Hash.ToLowerInvariant()
}

function Read-UInt32 {
  param([byte[]]$Bytes, [int]$At)
  return ([uint32]$Bytes[$At] -shl 24) -bor ([uint32]$Bytes[$At + 1] -shl 16) -bor ([uint32]$Bytes[$At + 2] -shl 8) -bor [uint32]$Bytes[$At + 3]
}

function Read-Png {
  param([string]$Path, [long]$MaxBytes)
  $file = Get-Item $Path
  if ($file.Length -gt $MaxBytes) { throw "$($file.Name) is $($file.Length) bytes; the limit is $MaxBytes." }
  $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
  if ($bytes.Length -lt 33 -or [BitConverter]::ToString($bytes, 0, 8) -ne "89-50-4E-47-0D-0A-1A-0A") { throw "$($file.Name) is not a PNG." }
  if ([System.Text.Encoding]::ASCII.GetString($bytes, 12, 4) -ne "IHDR") { throw "$($file.Name) has no IHDR chunk." }
  $text = @{}
  $latin1 = [System.Text.Encoding]::GetEncoding(28591)
  $at = 8
  while ($at + 12 -le $bytes.Length) {
    $length = Read-UInt32 $bytes $at
    $type = [System.Text.Encoding]::ASCII.GetString($bytes, $at + 4, 4)
    $data = $at + 8
    if ($data + $length + 4 -gt $bytes.Length) { throw "$($file.Name) is cut off." }
    if (($type -eq "tEXt" -or $type -eq "iTXt") -and $length -gt 0) {
      $chunk = [byte[]]$bytes[$data..($data + $length - 1)]
      $zero = [Array]::IndexOf($chunk, [byte]0)
      if ($zero -gt 0) {
        $key = $latin1.GetString($chunk, 0, $zero)
        if ($type -eq "tEXt") {
          $text[$key] = $latin1.GetString($chunk, $zero + 1, $chunk.Length - $zero - 1)
        } elseif ($chunk[$zero + 1] -eq 0) {
          $rest = $zero + 3
          for ($skip = 0; $skip -lt 2; $skip++) { $rest = [Array]::IndexOf($chunk, [byte]0, $rest) + 1 }
          if ($rest -gt 0) { $text[$key] = [System.Text.Encoding]::UTF8.GetString($chunk, $rest, $chunk.Length - $rest) }
        }
      }
    }
    if ($type -eq "IEND") { break }
    $at = $data + $length + 4
  }
  return [pscustomobject]@{
    Path = $file.FullName
    Width = Read-UInt32 $bytes 16
    Height = Read-UInt32 $bytes 20
    Text = $text
    Sha256 = Get-Sha256 $file.FullName
  }
}

function Get-LiveCatalog {
  try {
    $raw = (Invoke-WebRequest "$BaseUrl/cosmetics/catalog.json" -TimeoutSec 20 -Headers @{ "Cache-Control" = "no-cache" }).Content
  } catch {
    $status = $_.Exception.Response.StatusCode.value__
    if ($status -eq 404) {
      Write-Host "No live catalog yet; starting a new one."
      return [pscustomobject]@{ version = 1; capes = @(); collections = @(); creators = @() }
    }
    throw
  }
  if ($raw -is [byte[]]) { $raw = [System.Text.Encoding]::UTF8.GetString($raw) }
  $catalog = $raw | ConvertFrom-Json
  if ($catalog.version -ne 1) { throw "The live catalog has version $($catalog.version); this script writes version 1." }
  return $catalog
}

$catalog = Get-LiveCatalog
$capes = @($catalog.capes | Where-Object { $null -ne $_ })
$collections = @($catalog.collections | Where-Object { $null -ne $_ })
$creators = @($catalog.creators | Where-Object { $null -ne $_ })
$uploads = @()

function Read-Meta {
  param([string]$Dir, [string]$Name)
  $path = Join-Path $Dir $Name
  if (-not (Test-Path $path)) { throw "$path is missing." }
  return Get-Content $path -Raw -Encoding utf8 | ConvertFrom-Json
}

function Add-Picture {
  param([string]$Dir, [string]$Name, [long]$MaxBytes, [int]$MaxWidth, [int]$MaxHeight)
  $path = Join-Path $Dir $Name
  if (-not (Test-Path $path)) { return $null }
  $png = Read-Png $path $MaxBytes
  if ($png.Width -gt $MaxWidth -or $png.Height -gt $MaxHeight) { throw "$Name is $($png.Width) x $($png.Height); the limit is $MaxWidth x $MaxHeight." }
  $script:uploads += $png
  return [ordered]@{ sha256 = $png.Sha256 }
}

switch ($PSCmdlet.ParameterSetName) {
  "Remove" {
    if (-not ($capes | Where-Object { $_.item -ceq $Remove })) { throw "The live catalog has no cape $Remove." }
    $capes = @($capes | Where-Object { $_.item -cne $Remove })
    Write-Host "Removing $Remove from the catalog. Its files stay in R2, so clients that cached them keep working."
  }
  "RemoveCollection" {
    if (-not ($collections | Where-Object { $_.id -ceq $RemoveCollection })) { throw "The live catalog has no collection $RemoveCollection." }
    $collections = @($collections | Where-Object { $_.id -cne $RemoveCollection })
    Write-Host "Removing the collection $RemoveCollection."
  }
  "RemoveCreator" {
    if (-not ($creators | Where-Object { $_.id -ceq $RemoveCreator })) { throw "The live catalog has no creator $RemoveCreator." }
    $creators = @($creators | Where-Object { $_.id -cne $RemoveCreator })
    Write-Host "Removing the creator $RemoveCreator."
  }
  "Collection" {
    $dir = (Resolve-Path $Collection).Path
    $meta = Read-Meta $dir "collection.json"
    $id = [string]$meta.id
    Test-Id "id" $id
    $title = ([string]$meta.title).Trim()
    if (-not $title) { throw "title is empty." }
    Test-Text "title" $title 60
    $subtitle = [string]$meta.subtitle
    Test-Text "subtitle" $subtitle 120
    $entry = [ordered]@{
      id = $id
      title = $title
      subtitle = $subtitle
      items = Get-IdList "items" $meta.items
      order = if ($null -ne $meta.order) { [long]$meta.order } else { 1000 }
    }
    $banner = Add-Picture $dir "banner.png" $MaxBannerBytes 2048 1024
    if ($banner) { $entry.banner = $banner }
    $replaced = [bool]($collections | Where-Object { $_.id -ceq $id })
    $collections = @($collections | Where-Object { $_.id -cne $id }) + [pscustomobject]$entry
    if ($collections.Count -gt $MaxCollections) { throw "The catalog would have more than $MaxCollections collections." }
    if ($replaced) { Write-Host "Replacing the collection $id." } else { Write-Host "Adding the collection $id." }
  }
  "Creator" {
    $dir = (Resolve-Path $Creator).Path
    $meta = Read-Meta $dir "creator.json"
    $id = [string]$meta.id
    Test-Id "id" $id
    $name = ([string]$meta.name).Trim()
    if (-not $name) { throw "name is empty." }
    Test-Text "name" $name 40
    $entry = [ordered]@{
      id = $id
      name = $name
      links = Get-Links $meta.links
      items = Get-IdList "items" $meta.items
    }
    $since = Get-Date10 "since" $meta.since
    if ($since) { $entry.since = $since }
    $avatar = Add-Picture $dir "avatar.png" $MaxAvatarBytes 512 512
    if ($avatar) { $entry.avatar = $avatar }
    $banner = Add-Picture $dir "banner.png" $MaxBannerBytes 2048 1024
    if ($banner) { $entry.banner = $banner }
    $replaced = [bool]($creators | Where-Object { $_.id -ceq $id })
    $creators = @($creators | Where-Object { $_.id -cne $id }) + [pscustomobject]$entry
    if ($creators.Count -gt $MaxCreators) { throw "The catalog would have more than $MaxCreators creators." }
    if ($replaced) { Write-Host "Replacing the creator $id." } else { Write-Host "Adding the creator $id." }
  }
  "Publish" {
  $Folder = (Resolve-Path $Folder).Path
  $metaFile = if (Test-Path (Join-Path $Folder "cape.json")) { "cape.json" } else { "item.json" }
  $meta = Get-Content (Join-Path $Folder $metaFile) -Raw -Encoding utf8 | ConvertFrom-Json
  $item = [string]$meta.item
  if (-not (Test-Item $item)) { throw "item '$item' must be 1 to 64 characters of a-z, 0-9 and _, and not 'beta' or 'none'." }
  $label = ([string]$meta.label).Trim()
  if (-not $label) { throw "label is empty." }
  Test-Text "label" $label 40
  $hint = [string]$meta.hint
  $locked = [string]$meta.locked
  $about = [string]$meta.about
  Test-Text "hint" $hint 120
  Test-Text "locked" $locked 120
  Test-Text "about" $about 600
  $order = if ($null -ne $meta.order) { [long]$meta.order } else { 1000 }

  $category = if ($meta.category) { [string]$meta.category } else { "cape" }
  Test-Id "category" $category 32
  $isModel = $ModelCategories -ccontains $category
  if (-not $isModel -and $category -cne "cape") { throw "The category '$category' has no art the client can load. Use cape or one of: $($ModelCategories -join ', ')." }

  $texture = Read-Png (Join-Path $Folder "texture.png") $MaxTextureBytes
  if ($isModel) {
    if ($texture.Width -lt 1 -or $texture.Width -gt $MaxModelTextureSide -or $texture.Height -lt 1 -or $texture.Height -gt $MaxModelTextureSide) {
      throw "texture.png is $($texture.Width) x $($texture.Height); a model texture is at most $MaxModelTextureSide x $MaxModelTextureSide."
    }
  } elseif ($texture.Width -ne 64 -or $texture.Height -ne 32) {
    throw "texture.png is $($texture.Width) x $($texture.Height); it must be 64 x 32."
  }
  $uploads += $texture

  $entry = [ordered]@{
    item = $item
    label = $label
    hint = $hint
    locked = $locked
    about = $about
    order = $order
    texture = [ordered]@{ sha256 = $texture.Sha256 }
  }

  $entry.category = $category
  $tags = Get-IdList "tags" $meta.tags
  if ($tags.Count -gt 16 -or ($tags | Where-Object { $_.Length -gt 32 })) { throw "tags: at most 16, each at most 32 characters." }
  $entry.tags = $tags
  $added = Get-Date10 "added" $meta.added
  if ($added) { $entry.added = $added }
  foreach ($link in @("creator", "collection")) {
    $value = $meta.$link
    if ($value) {
      Test-Id $link ([string]$value)
      $entry[$link] = [string]$value
    } else {
      $entry[$link] = $null
    }
  }
  $source = if ($meta.source) { [string]$meta.source } else { "code" }
  if ($source -cnotin @("code", "coins", "free", "private")) { throw "source must be code, coins, free or private." }
  $price = $meta.price_coins
  if ($source -eq "coins") {
    if ($null -eq $price -or [long]$price -lt 0 -or [long]$price -gt $MaxPrice) { throw "source coins needs price_coins from 0 to $MaxPrice." }
    $entry.price_coins = [long]$price
  } else {
    if ($null -ne $price) { throw "price_coins must be null unless source is coins." }
    $entry.price_coins = $null
  }
  $entry.source = $source

  if ($isModel) {
    $geometryPath = Join-Path $Folder "geometry.json"
    if (-not (Test-Path $geometryPath)) { throw "$geometryPath is missing." }
    $geometryFile = Get-Item $geometryPath
    if ($geometryFile.Length -gt $MaxModelBytes) { throw "geometry.json is $($geometryFile.Length) bytes; the limit is $MaxModelBytes." }
    $geometry = Get-Content $geometryPath -Raw -Encoding utf8 | ConvertFrom-Json
    $versionParts = ([string]$geometry.format_version).Split(".")
    if ($versionParts.Count -lt 2 -or -not (([int]$versionParts[0] -gt 1) -or ([int]$versionParts[0] -eq 1 -and [int]$versionParts[1] -ge 12))) {
      throw "geometry.json needs format_version 1.12.0 or newer (Blockbench: Bedrock Entity, format 1.12 or later)."
    }
    $shape = @($geometry.'minecraft:geometry')[0]
    if (-not $shape) { throw "geometry.json has no minecraft:geometry entry." }
    if ([int]$shape.description.texture_width -ne $texture.Width -or [int]$shape.description.texture_height -ne $texture.Height) {
      throw "geometry.json texture_width and texture_height must be $($texture.Width) and $($texture.Height), the size of texture.png."
    }
    $bones = @($shape.bones)
    if ($bones.Count -gt $MaxBones) { throw "geometry.json has $($bones.Count) bones; the limit is $MaxBones." }
    $cubeCount = 0
    foreach ($bone in $bones) { $cubeCount += @($bone.cubes).Count }
    if ($cubeCount -lt 1 -or $cubeCount -gt $MaxCubes) { throw "geometry.json has $cubeCount cubes; it needs 1 to $MaxCubes." }
    $attach = [string]$meta.attach
    if ($Attaches -cnotcontains $attach) { throw "attach '$attach' must be one of: $($Attaches -join ', ')." }
    $geometrySha = Get-Sha256 $geometryPath
    $entry.model = [ordered]@{ sha256 = $geometrySha }
    $entry.model_texture = [ordered]@{ sha256 = $texture.Sha256 }
    $entry.attach = $attach
    if ($meta.over_armour -eq $true) { $entry.over_armour = $true }
    $uploads += [pscustomobject]@{ Path = $geometryFile.FullName; Sha256 = $geometrySha; Extension = "json"; ContentType = "application/json" }
    Write-Host "Model: $cubeCount cubes in $($bones.Count) bones, worn on the $attach."
  }

  $hdPath = Join-Path $Folder "hd.png"
  if (Test-Path $hdPath) {
    $hd = Read-Png $hdPath $MaxHdBytes
    if ($hd.Width % $FrontWidth -ne 0 -or $hd.Height % $FrontHeight -ne 0) {
      throw "hd.png is $($hd.Width) x $($hd.Height); it must be a grid of $FrontWidth x $FrontHeight frames (tools/cape-frames.py --scale 15)."
    }
    $frames = ($hd.Width / $FrontWidth) * ($hd.Height / $FrontHeight)
    if ($frames -lt 1 -or $frames -gt $MaxHdFrames) { throw "hd.png has $frames frames; the limit is $MaxHdFrames." }
    $ms = if ($FrameMs) { $FrameMs } elseif ($hd.Text.ContainsKey("frame_ms")) { [int]$hd.Text["frame_ms"] } else { 0 }
    if ($ms -lt 1 -or $ms -gt $MaxFrameMs) { throw "hd.png needs a frame_ms text chunk (tools/cape-frames.py writes it) or -FrameMs, from 1 to $MaxFrameMs." }
    $entry.hd = [ordered]@{ sha256 = $hd.Sha256; frame_ms = $ms }
    $uploads += $hd
    Write-Host "HD art: $frames frames, $ms ms each."
  }

  $replaced = [bool]($capes | Where-Object { $_.item -ceq $item })
  $capes = @($capes | Where-Object { $_.item -cne $item }) + [pscustomobject]$entry
  if ($capes.Count -gt $MaxCapes) { throw "The catalog would have $($capes.Count) capes; clients read at most $MaxCapes." }
  if ($replaced) { Write-Host "Replacing $item in the catalog." } else { Write-Host "Adding $item to the catalog." }
  }
}

$next = [ordered]@{
  version = 1
  capes = @($capes | Sort-Object @{ Expression = { [long]$_.order } }, @{ Expression = { $_.item } })
  collections = @($collections | Sort-Object @{ Expression = { [long]$_.order } }, @{ Expression = { $_.id } })
  creators = @($creators | Sort-Object @{ Expression = { $_.id } })
}
$catalogFile = Join-Path $work "catalog.json"
[System.IO.File]::WriteAllText($catalogFile, ($next | ConvertTo-Json -Depth 8), [System.Text.UTF8Encoding]::new($false))
if ((Get-Item $catalogFile).Length -gt $MaxCatalogBytes) { throw "catalog.json is larger than the 1 MiB clients accept." }

if ($DryRun) {
  Get-Content $catalogFile
  Write-Host ""
  Write-Host "Dry run: nothing was uploaded. The new catalog is in $catalogFile."
  return
}

& npx --yes wrangler@4 whoami *> $null
if ($LASTEXITCODE -ne 0) { throw "Not logged in to Cloudflare. Run: npx wrangler login" }

foreach ($upload in $uploads) {
  $extension = if ($upload.Extension) { $upload.Extension } else { "png" }
  $contentType = if ($upload.ContentType) { $upload.ContentType } else { "image/png" }
  Invoke-Wrangler @("r2", "object", "put", "$Bucket/cosmetics/files/$($upload.Sha256).$extension", "--file", $upload.Path, "--content-type", $contentType, "--remote")
}
Invoke-Wrangler @("r2", "object", "put", "$Bucket/cosmetics/catalog.json", "--file", $catalogFile, "--content-type", "application/json", "--remote")

Write-Host ""
Write-Host "Published the catalog: $BaseUrl/cosmetics/catalog.json"
Write-Host "Clients load it at their next start."

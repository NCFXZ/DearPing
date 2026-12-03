param([string[]]$Only = @())
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$toolRoot = Join-Path $repoRoot 'windows/.animation-tools'
$ffmpeg = Join-Path $toolRoot 'package/ffmpeg.exe'
if (!(Test-Path -LiteralPath $ffmpeg)) { throw 'Install @ffmpeg-installer/win32-x64 into windows/.animation-tools/package first.' }
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $repoRoot 'shared/assets/avatars/animation-generation-idle-2026-12-02.json') | ConvertFrom-Json
$size = [int]$manifest.format.frameSize
$fps = [int]$manifest.format.fps
$columns = [int]$manifest.format.columns
$rows = [int]$manifest.format.rows
$outputRoot = Join-Path $repoRoot 'shared/ui/src/assets/avatars/animations'
$previewRoot = Join-Path $repoRoot 'shared/assets/avatars/animation-previews'
New-Item -ItemType Directory -Force -Path $outputRoot,$previewRoot | Out-Null
$jpeg = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -EQ 'image/jpeg'
$quality = [Drawing.Imaging.EncoderParameters]::new(1)
$quality.Param[0] = [Drawing.Imaging.EncoderParameter]::new([Drawing.Imaging.Encoder]::Quality,[long]95)
$clips = @(
  @{ Name='blink'; Keys=@(0,1,2,3,4,5,6,7,8,7,6,5,4,3,2,1,0); Count=17 }
)
$results = @()
foreach ($character in $manifest.characters) {
  if ($Only.Count -and $character.id -notin $Only) { continue }
  $work = Join-Path $toolRoot ('frames-idle-direct-60/' + $character.id)
  $keys = Join-Path $work 'keys'
  New-Item -ItemType Directory -Force -Path $keys | Out-Null
  $source = [Drawing.Image]::FromFile((Join-Path $repoRoot $character.sheetSource))
  $cellW = $source.Width / [double]$manifest.format.sourceGrid.columns
  $cellH = $source.Height / [double]$manifest.format.sourceGrid.rows
  if ([Math]::Abs($cellW - $cellH) -gt 3) { $source.Dispose(); throw ('Invalid source grid: ' + $character.id) }
  for ($index=0; $index -lt 9; $index++) {
    $bitmap = [Drawing.Bitmap]::new($size,$size)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.Clear([Drawing.Color]::Black)
    $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $rect = [Drawing.RectangleF]::new(($index % 3)*$cellW,[Math]::Floor($index/3)*$cellH,$cellW,$cellH)
    $g.DrawImage($source,[Drawing.RectangleF]::new(0,0,$size,$size),$rect,[Drawing.GraphicsUnit]::Pixel)
    $bitmap.Save((Join-Path $keys ('key{0:D2}.png' -f $index)),[Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bitmap.Dispose()
  }
  # Use the same frontal frame in thumbnails and animation to prevent an identity/crop jump.
  $thumbnail = [Drawing.Bitmap]::new(512,512)
  $tg = [Drawing.Graphics]::FromImage($thumbnail)
  $tg.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $tg.DrawImage($source,[Drawing.RectangleF]::new(0,0,512,512),[Drawing.RectangleF]::new(0,0,$cellW,$cellH),[Drawing.GraphicsUnit]::Pixel)
  $thumbnail.Save((Join-Path $repoRoot ('shared/ui/src/assets/avatars/'+$character.id+'.jpg')),$jpeg,$quality)
  $tg.Dispose(); $thumbnail.Dispose(); $source.Dispose()
  $atlas = [Drawing.Bitmap]::new($size*$columns,$size*$rows)
  $ag = [Drawing.Graphics]::FromImage($atlas)
  $ag.Clear([Drawing.Color]::Black)
  $allFrames = [Collections.Generic.List[string]]::new()
  $ranges = @{}
  foreach ($clip in $clips) {
    $clipDir = Join-Path $work $clip.Name
    New-Item -ItemType Directory -Force -Path $clipDir | Out-Null
    for ($i=0; $i -lt $clip.Keys.Count; $i++) {
      Copy-Item -LiteralPath (Join-Path $keys ('key{0:D2}.png' -f $clip.Keys[$i])) -Destination (Join-Path $clipDir ('in{0:D2}.png' -f $i)) -Force
    }
    for ($i=0; $i -lt $clip.Keys.Count; $i++) {
      Copy-Item -LiteralPath (Join-Path $keys ('key{0:D2}.png' -f $clip.Keys[$i])) -Destination (Join-Path $clipDir ('out{0:D2}.png' -f ($i+1))) -Force
    }
    $ranges[$clip.Name]=@{Start=$allFrames.Count;Count=$clip.Count}
    for ($i=1; $i -le $clip.Count; $i++) {
      $framePath = Join-Path $clipDir ('out{0:D2}.png' -f $i)
      if (!(Test-Path -LiteralPath $framePath)) { throw ('Missing frame: '+$framePath) }
      $frame = [Drawing.Image]::FromFile($framePath)
      $slot = $allFrames.Count
      $ag.DrawImageUnscaled($frame,($slot % $columns)*$size,[Math]::Floor($slot/$columns)*$size)
      $frame.Dispose(); $allFrames.Add($framePath)
    }
  }
  if ($allFrames.Count -ne $manifest.format.frameCount) { throw 'Wrong atlas frame count' }
  $atlasPath = Join-Path $outputRoot ($character.id+'-60fps.jpg')
  $atlas.Save($atlasPath,$jpeg,$quality)
  $ag.Dispose(); $atlas.Dispose()
  # A separately playable 60fps MP4 is a review artifact, not an application dependency.
  $review = Join-Path $work 'review'
  New-Item -ItemType Directory -Force -Path $review | Out-Null
  $order = [Collections.Generic.List[int]]::new()
  1..36 | ForEach-Object { $order.Add(0) }
  @(0,3,6,8,8,9,10,11,12,13,14,15,16,16,16,0) | ForEach-Object { $order.Add($_) }
  1..12 | ForEach-Object { $order.Add(0) }
  1..180 | ForEach-Object { $order.Add(0) }
  for ($i=0; $i -lt $order.Count; $i++) { Copy-Item -LiteralPath $allFrames[$order[$i]] -Destination (Join-Path $review ('frame{0:D3}.png' -f $i)) -Force }
  & $ffmpeg -hide_banner -loglevel error -y -threads 2 -framerate $fps -i (Join-Path $review 'frame%03d.png') -frames:v $order.Count -c:v libx264 -crf 16 -pix_fmt yuv420p -movflags +faststart (Join-Path $previewRoot ($character.id+'.mp4'))
  if ($LASTEXITCODE -ne 0) { throw ('Preview encode failed: '+$character.id) }
  $result=[ordered]@{id=$character.id;fps=$fps;frameSize=$size;frames=$allFrames.Count;columns=$columns;rows=$rows;bytes=(Get-Item -LiteralPath $atlasPath).Length;previewFrames=$order.Count;posePreviewOnly=$true;activeStates=@('idle')}
  $results += $result
  Write-Output ($result | ConvertTo-Json -Compress)
}
$quality.Dispose()
$results | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $toolRoot 'animation-build-results.json')

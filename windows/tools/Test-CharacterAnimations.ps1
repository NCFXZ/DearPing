$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition 'public static class IdleFrameDiff { public static double Mean(byte[] a,byte[] b){long sum=0;for(int i=0;i<a.Length;i+=4){for(int c=0;c<3;c++)sum+=System.Math.Abs((int)a[i+c]-b[i+c]);}return (double)sum/(a.Length/4*3);} }'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $repoRoot 'shared/assets/avatars/animation-generation-idle-2026-12-02.json') | ConvertFrom-Json
$ffmpeg = Join-Path $repoRoot 'windows/.animation-tools/package/ffmpeg.exe'
$size = [int]$manifest.format.frameSize
$columns = [int]$manifest.format.columns
$rows = [int]$manifest.format.rows
$reviewRoot = Join-Path $repoRoot 'shared/assets/avatars/frame-review'
New-Item -ItemType Directory -Force -Path $reviewRoot | Out-Null
$audit = @()
$overview = [Drawing.Bitmap]::new(1280,1840)
$g = [Drawing.Graphics]::FromImage($overview)
$g.Clear([Drawing.ColorTranslator]::FromHtml('#f7f7f5'))
$g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$font = [Drawing.Font]::new('Microsoft YaHei UI',14,[Drawing.FontStyle]::Regular,[Drawing.GraphicsUnit]::Pixel)
$brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#1d1d1f'))
$row = 0
foreach ($actor in $manifest.characters) {
  $relative = 'shared/ui/src/assets/avatars/animations/'+$actor.id+'-60fps.jpg'
  $path = Join-Path $repoRoot $relative
  $bitmap = [Drawing.Bitmap]::new($path)
  if ($bitmap.Width -ne $size*$columns -or $bitmap.Height -ne $size*$rows) { throw ('Invalid atlas dimensions: '+$actor.id) }
  $hashes = @()
  $neutralPixels=$null; $neutralDifference=0.0
  for ($i=0; $i -lt 17; $i++) {
    $rect = [Drawing.Rectangle]::new(($i%$columns)*$size,[Math]::Floor($i/$columns)*$size,$size,$size)
    $tile = $bitmap.Clone($rect,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $bits = $tile.LockBits([Drawing.Rectangle]::new(0,0,$size,$size),[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $pixels = [byte[]]::new([Math]::Abs($bits.Stride)*$size)
    [Runtime.InteropServices.Marshal]::Copy($bits.Scan0,$pixels,0,$pixels.Length)
    $tile.UnlockBits($bits)
    if ($i -eq 0) { $neutralPixels=$pixels }
    if ($i -eq 16) { $neutralDifference=[IdleFrameDiff]::Mean($neutralPixels,$pixels) }
    $hasher = [Security.Cryptography.SHA256]::Create()
    $hashes += [Convert]::ToHexString($hasher.ComputeHash($pixels))
    $hasher.Dispose(); $tile.Dispose()
  }
  if (@($hashes | Select-Object -Unique).Count -lt 9) { throw ('Too few distinct blink poses: '+$actor.id) }
  if ($neutralDifference -gt 0.2) { throw ('Blink neutral boundary exceeds JPEG rounding tolerance: '+$actor.id) }
  $video = Join-Path $repoRoot ('shared/assets/avatars/animation-previews/'+$actor.id+'.mp4')
  $log = Join-Path $repoRoot ('windows/.animation-tools/'+$actor.id+'-probe.txt')
  $progress = & $ffmpeg -hide_banner -nostdin -i $video -map 0:v:0 -f null NUL -progress pipe:1 2> $log
  if ($LASTEXITCODE -ne 0) { throw ('Preview decode failed: '+$actor.id) }
  if ((Get-Content -Raw -LiteralPath $log) -notmatch ', 60 fps,') { throw ('Wrong encoded fps: '+$actor.id) }
  $frameLine = @($progress | Where-Object { $_ -match '^frame=' })[-1]
  $decodedFrames = [int]($frameLine -replace '^frame=','')
  if ($decodedFrames -ne 244) { throw ('Wrong review frame count: '+$actor.id) }
  $audit += [pscustomobject][ordered]@{id=$actor.id;file=$relative;fps=60;width=$bitmap.Width;height=$bitmap.Height;frames=17;blinkPixelHashes=$hashes;neutralMeanAbsoluteError=$neutralDifference;sha256=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash;bytes=(Get-Item -LiteralPath $path).Length;previewFrames=$decodedFrames;posePreviewOnly=$true;activeStates=@('idle')}
  $g.DrawString($actor.name,$font,$brush,[single]8,[single]($row*184+8))
  $column=0
  foreach ($index in @(0,3,6,8,12,16)) {
    $source=[Drawing.Rectangle]::new(($index%$columns)*$size,[Math]::Floor($index/$columns)*$size,$size,$size)
    $g.DrawImage($bitmap,[Drawing.Rectangle]::new(200+$column*176,$row*184+8,168,168),$source,[Drawing.GraphicsUnit]::Pixel)
    $column++
  }
  $film = [Drawing.Bitmap]::new($columns*160,$rows*180)
  $fg = [Drawing.Graphics]::FromImage($film)
  $fg.Clear([Drawing.ColorTranslator]::FromHtml('#f7f7f5'))
  $fg.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  for ($i=0; $i -lt 17; $i++) {
    $x=($i%$columns)*160; $y=[Math]::Floor($i/$columns)*180
    $fg.DrawImage($bitmap,[Drawing.Rectangle]::new($x,$y,160,160),[Drawing.Rectangle]::new(($i%$columns)*$size,[Math]::Floor($i/$columns)*$size,$size,$size),[Drawing.GraphicsUnit]::Pixel)
    $fg.DrawString([string]$i,$font,$brush,[single]($x+4),[single]($y+160))
  }
  $film.Save((Join-Path $reviewRoot ($actor.id+'.jpg')),[Drawing.Imaging.ImageFormat]::Jpeg)
  $fg.Dispose();$film.Dispose();
  # Enlarge the upper face in every frame to inspect eyelids, pupils and glasses.
  $eyes=[Drawing.Bitmap]::new(1440,396)
  $eg=[Drawing.Graphics]::FromImage($eyes);$eg.Clear([Drawing.ColorTranslator]::FromHtml('#f7f7f5'))
  for($i=0;$i -lt 17;$i++){
    $x=($i%6)*240;$y=[Math]::Floor($i/6)*132
    $roi=[Drawing.Rectangle]::new(($i%$columns)*$size+64,[Math]::Floor($i/$columns)*$size+88,200,92)
    $eg.DrawImage($bitmap,[Drawing.Rectangle]::new($x,$y,240,110),$roi,[Drawing.GraphicsUnit]::Pixel)
    $eg.DrawString([string]$i,$font,$brush,[single]($x+4),[single]($y+112))
  }
  $eyes.Save((Join-Path $reviewRoot ($actor.id+'-eyes.jpg')),[Drawing.Imaging.ImageFormat]::Jpeg)
  $eg.Dispose();$eyes.Dispose();$bitmap.Dispose(); $row++
}
$g.Dispose();$font.Dispose();$brush.Dispose()
$overview.Save((Join-Path $repoRoot 'shared/assets/avatars/animation-review-contact.jpg'),[Drawing.Imaging.ImageFormat]::Jpeg)
$overview.Dispose()
$report = [ordered]@{date='2026-12-02';fps=60;actors=$audit}
$report | ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $repoRoot 'shared/assets/avatars/animation-validation-2026-12-02.json')
$audit | Select-Object id,fps,frames,previewFrames,bytes | Format-Table -AutoSize

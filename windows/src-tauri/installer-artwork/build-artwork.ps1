[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing.Common

function Get-ArtColor {
    param([string]$Hex, [int]$Alpha = 255)
    [System.Drawing.Color]::FromArgb($Alpha, [System.Drawing.ColorTranslator]::FromHtml($Hex))
}

function Set-Quality {
    param([System.Drawing.Graphics]$Graphics)
    $Graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $Graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $Graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
}

function Add-Halo {
    param(
        [System.Drawing.Graphics]$Graphics,
        [System.Drawing.RectangleF]$Bounds,
        [System.Drawing.Color]$Color
    )

    $shape = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $shape.AddEllipse($Bounds)
    $brush = [System.Drawing.Drawing2D.PathGradientBrush]::new($shape)
    try {
        $brush.CenterColor = $Color
        $brush.SurroundColors = [System.Drawing.Color[]]@([System.Drawing.Color]::FromArgb(0, $Color))
        $Graphics.FillPath($brush, $shape)
    } finally {
        $brush.Dispose()
        $shape.Dispose()
    }
}

function Add-Contour {
    param(
        [System.Drawing.Graphics]$Graphics,
        [System.Drawing.Color]$Color,
        [single]$VerticalOffset = 0
    )

    $pen = [System.Drawing.Pen]::new($Color, [single]1)
    try {
        # Leave the mark at the center clear and carry the line toward the lower edge.
        $Graphics.DrawBezier($pen, -21, (256 + $VerticalOffset),
            35, (207 + $VerticalOffset), 100, (302 + $VerticalOffset), 182, (216 + $VerticalOffset))
    } finally {
        $pen.Dispose()
    }
}

function Write-Bitmap {
    param(
        [string]$Name,
        [int]$Width,
        [int]$Height,
        [scriptblock]$Draw
    )

    # Keep all physical pixels so the installer can scale down on high-DPI screens.
    $scale = 3
    $bitmap = [System.Drawing.Bitmap]::new($Width * $scale, $Height * $scale, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        Set-Quality $graphics
        $graphics.ScaleTransform($scale, $scale)
        $bitmap.SetResolution(96 * $scale, 96 * $scale)
        & $Draw $graphics
        $bitmap.Save((Join-Path $PSScriptRoot $Name), [System.Drawing.Imaging.ImageFormat]::Bmp)
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

$exporter = Join-Path $PSScriptRoot '../../../shared/assets/icon/tools/export-icons.js'
$logoPath = (New-TemporaryFile).FullName
$logo = $null
try {
    & node $exporter --png 512 $logoPath
    if ($LASTEXITCODE) { throw 'Could not render the official icon.' }
    $logo = [System.Drawing.Image]::FromFile($logoPath)
    Write-Bitmap -Name 'header.bmp' -Width 150 -Height 57 -Draw {
        param($graphics)

        $white = [System.Drawing.Color]::White
        $panel = [System.Drawing.Rectangle]::new(0, 0, 150, 57)
        $base = [System.Drawing.Drawing2D.LinearGradientBrush]::new($panel, $white, (Get-ArtColor '#FBEEF1'), [single]0)
        try {
            $stops = [System.Drawing.Drawing2D.ColorBlend]::new(4)
            $stops.Positions = [single[]]@(0, 0.30, 0.71, 1)
            $stops.Colors = [System.Drawing.Color[]]@($white, $white, (Get-ArtColor '#FEF8F9'), (Get-ArtColor '#FBEEF1'))
            $base.InterpolationColors = $stops
            $graphics.FillRectangle($base, $panel)
        } finally {
            $base.Dispose()
        }
        Add-Halo $graphics ([System.Drawing.RectangleF]::new(96, 4, 52, 56)) (Get-ArtColor '#C88F9B' 51)
        $graphics.DrawImage($logo, [System.Drawing.Rectangle]::new(102, 7, 42, 42))
    }

    Write-Bitmap -Name 'sidebar.bmp' -Width 164 -Height 314 -Draw {
        param($graphics)

        $panel = [System.Drawing.Rectangle]::new(0, 0, 164, 314)
        $base = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
            $panel, (Get-ArtColor '#FCF9F5'), (Get-ArtColor '#F6E4E9'), [single]112
        )
        try {
            $graphics.FillRectangle($base, $panel)
        } finally {
            $base.Dispose()
        }
        Add-Halo $graphics ([System.Drawing.RectangleF]::new(-40, 14, 220, 214)) (Get-ArtColor '#FFFFFF' 125)
        Add-Halo $graphics ([System.Drawing.RectangleF]::new(-50, 205, 215, 172)) (Get-ArtColor '#EDB3C1' 85)
        Add-Contour $graphics (Get-ArtColor '#BF7C90' 53)
        Add-Contour $graphics (Get-ArtColor '#C58A9C' 48) 13
        Add-Contour $graphics (Get-ArtColor '#D199AA' 41) 26
        Add-Halo $graphics ([System.Drawing.RectangleF]::new(18, 105, 128, 123)) (Get-ArtColor '#9B596C' 53)
        $graphics.DrawImage($logo, [System.Drawing.Rectangle]::new(35, 99, 94, 94))
    }
} finally {
    if ($logo) { $logo.Dispose() }
    Remove-Item -LiteralPath $logoPath
}

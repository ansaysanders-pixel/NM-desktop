param([string]$Output)
# Renders the iOS app icon: a full-bleed 1024x1024 version (no alpha channel) of the
# "NM" tile shipped with Android (android/app/src/main/res/drawable-nodpi/nmdesk_icon.png).
# Geometry below is that 256px drawing scaled by four; iOS applies its own corner mask,
# so the tile fills the whole canvas instead of keeping the rounded square outline.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$size = 1024
$s = 4.0
function F([double]$v) { [single]($v * $s) }
function Rgb([int]$r, [int]$g, [int]$b) { [System.Drawing.Color]::FromArgb(255, $r, $g, $b) }

$bitmap = [System.Drawing.Bitmap]::new($size, $size, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$graphics.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality

$tile = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
    [System.Drawing.PointF]::new((F 0), (F 0)), [System.Drawing.PointF]::new((F 256), (F 256)), (Rgb 23 36 80), (Rgb 43 92 255))
$tile.WrapMode = [System.Drawing.Drawing2D.WrapMode]::TileFlipXY
$graphics.FillRectangle($tile, [single]0, [single]0, [single]$size, [single]$size)

$white = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::White)
$top = F 95
$bottom = F 173
# Stems: x, width (256px units), full height of the glyph band.
foreach ($stem in @(@(32, 22), @(86, 21), @(127, 20), @(199, 22))) {
    $graphics.FillRectangle($white, (F $stem[0]), $top, (F $stem[1]), ($bottom - $top))
}
# Diagonals are clipped to the glyph band, which gives the flat cut of the N joints and of the M's baseline vertex.
$graphics.SetClip([System.Drawing.RectangleF]::new([single]0, $top, [single]$size, ($bottom - $top)))
function Diagonal([double]$x1, [double]$y1, [double]$x2, [double]$y2, [double]$width) {
    $pen = [System.Drawing.Pen]::new([System.Drawing.Color]::White, (F $width))
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Flat
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Flat
    $graphics.DrawLine($pen, (F $x1), (F $y1), (F $x2), (F $y2))
    $pen.Dispose()
}
Diagonal 42.5 90 96 177 20
Diagonal 151.5 90 173 177 17.5
Diagonal 194.5 90 173 177 17.5
$graphics.ResetClip()
$dot = [System.Drawing.SolidBrush]::new((Rgb 111 215 255))
$graphics.FillEllipse($dot, (F 184.5), (F 25.5), (F 38), (F 38))
$graphics.Dispose()
$parent = Split-Path -Parent $Output
if ($parent -and -not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
$bitmap.Save($Output, [System.Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()
Write-Host "Wrote $Output"

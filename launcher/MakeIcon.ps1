param([Parameter(Mandatory)][string]$Destination)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$sizes = 16,24,32,48,64,128,256
$frames = foreach ($n in $sizes) {
    $bitmap = [Drawing.Bitmap]::new($n,$n)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $g.ScaleTransform([single]($n / 64),[single]($n / 64))
    $g.Clear([Drawing.Color]::FromArgb(16,31,39))
    $pen = [Drawing.Pen]::new([Drawing.Color]::FromArgb(105,240,192),[single]4.7)
    $pen.LineJoin='Round'; $pen.StartCap='Round'; $pen.EndCap='Round'
    try {
        # A connected M and C, with a short lane marking under the letters.
        $g.DrawLines($pen, [Drawing.Point[]]@([Drawing.Point]::new(7,40),[Drawing.Point]::new(12,21),[Drawing.Point]::new(20,33),[Drawing.Point]::new(31,21),[Drawing.Point]::new(27,40)))
        $g.DrawLines($pen, [Drawing.Point[]]@([Drawing.Point]::new(56,22),[Drawing.Point]::new(44,22),[Drawing.Point]::new(36,29),[Drawing.Point]::new(34,35),[Drawing.Point]::new(38,40),[Drawing.Point]::new(50,40)))
        $pen.Width=2; $g.DrawLine($pen,10,48,30,48); $g.DrawLine($pen,36,48,47,48)
        $ms=[IO.MemoryStream]::new()
        try {$bitmap.Save($ms,[Drawing.Imaging.ImageFormat]::Png); ,$ms.ToArray()} finally {$ms.Dispose()}
    } finally {$pen.Dispose(); $g.Dispose(); $bitmap.Dispose()}
}
$writer=[IO.BinaryWriter]::new([IO.File]::Create($Destination))
try {
    $writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$sizes.Count)
    $at=6 + 16 * $sizes.Count
    for ($i=0;$i -lt $sizes.Count;$i++) {
        $size=[byte]($sizes[$i] % 256)
        $writer.Write($size); $writer.Write($size); $writer.Write([uint16]0)
        $writer.Write([uint16]1); $writer.Write([uint16]32); $writer.Write([uint32]$frames[$i].Length)
        $writer.Write([uint32]$at); $at += $frames[$i].Length
    }
    foreach ($frame in $frames){ $writer.Write([byte[]]$frame) }
} finally {$writer.Dispose()}

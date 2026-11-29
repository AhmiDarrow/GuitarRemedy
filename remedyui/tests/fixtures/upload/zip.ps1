# zip.ps1 <out.zip> <name=path>...: a deflate zip with the given entry names (forward slashes).
$out = $args[0]
Add-Type -AssemblyName System.IO.Compression
Remove-Item -Force $out -ErrorAction SilentlyContinue
$fs = [IO.File]::Open($out, 'CreateNew')
$zip = New-Object IO.Compression.ZipArchive($fs, [IO.Compression.ZipArchiveMode]::Create)
foreach ($pair in $args[1..($args.Count - 1)]) {
  $name, $path = $pair -split '=', 2
  $e = $zip.CreateEntry($name, [IO.Compression.CompressionLevel]::Optimal)
  $w = $e.Open(); $b = [IO.File]::ReadAllBytes($path); $w.Write($b, 0, $b.Length); $w.Dispose()
}
$zip.Dispose(); $fs.Dispose()

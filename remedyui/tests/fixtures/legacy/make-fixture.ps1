# Makes leveldb/: headless Edge stores make-fixture.js's data under http://tauri.localhost (the origin
# GuitarRemedy 0.3.x served on Windows), twice, in a fresh profile.
# Usage: make-fixture.ps1 <work folder holding make-fixture.js> (outside the repo).
param([Parameter(Mandatory)][string]$root)
$ErrorActionPreference = "Stop"
Remove-Item -Recurse -Force "$root/profile" -ErrorAction SilentlyContinue
$js = Get-Content -Raw -Encoding utf8 "$root/make-fixture.js"
$html = "<!doctype html><meta charset=utf-8><body><script>$js</script>"
$port = 8765
$server = Start-Job -ArgumentList $html, $port {
  param($html, $port)
  $l = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $port); $l.Start()
  $body = [Text.Encoding]::UTF8.GetBytes($html)
  while ($true) {
    $c = $l.AcceptTcpClient(); $s = $c.GetStream(); $s.ReadTimeout = 2000
    try { $buf = New-Object byte[] 8192; [void]$s.Read($buf, 0, $buf.Length)
      $h = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Type: text/html; charset=utf-8`r`nContent-Length: $($body.Length)`r`nConnection: close`r`n`r`n")
      $s.Write($h, 0, $h.Length); $s.Write($body, 0, $body.Length) } catch {}
    $c.Close()
  }
}
try {
  Start-Sleep 3
  $edge = "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"
  foreach ($run in 1, 2) {
    $a = "--headless=new --disable-gpu --no-first-run --no-default-browser-check --disable-sync --user-data-dir=$root/profile --host-resolver-rules=`"MAP tauri.localhost:80 127.0.0.1:$port`" --virtual-time-budget=15000 --dump-dom http://tauri.localhost/#$run"
    $p = Start-Process $edge -ArgumentList $a -PassThru -RedirectStandardOutput "$root/dom$run.txt" -RedirectStandardError "$root/err$run.txt"
    if (-not $p.WaitForExit(40000)) { "run $run timed out"; Stop-Process -Id $p.Id -Force }
    Get-Content "$root/dom$run.txt" -Encoding utf8 | Select-String -Pattern ">stored[^<]*" | % { $_.Matches.Value }
    Start-Sleep 3
  }
} finally { Stop-Job $server; Remove-Job $server -Force }
Get-ChildItem "$root/profile/Default/Local Storage" -Recurse -ErrorAction SilentlyContinue | % { "$($_.FullName) $($_.Length)" }

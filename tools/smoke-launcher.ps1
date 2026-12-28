param([Parameter(Mandatory)][string]$Launcher)
$ErrorActionPreference = "Stop"
$file = Get-Item $Launcher
$process = Start-Process $file.FullName -WorkingDirectory $file.DirectoryName -PassThru
$null = $process.Handle
if ($process.WaitForExit(20000)) {
  throw "$($file.Name) exited within 20 seconds with code 0x$($process.ExitCode.ToString('x8'))"
}
Stop-Process -Id $process.Id -Force
Write-Host "$($file.Name) was still running after 20 seconds."

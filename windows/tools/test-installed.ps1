param([string]$Version = '1.0.0')

$ErrorActionPreference = 'Stop'
$qaRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$qaArtifacts = Join-Path $qaRoot 'release-artifacts/native-acceptance'
New-Item -ItemType Directory -Force -Path $qaArtifacts | Out-Null
$qaInstall = Join-Path $qaArtifacts 'install-test'
if (!$qaInstall.StartsWith($qaRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid QA directory' }
$qaSetup = Join-Path $qaRoot ('windows/src-tauri/target/release/bundle/nsis/DearPing_' + $Version + '_x64-setup.exe')
$qaExe = Join-Path $qaInstall 'DearPing.exe'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$originalRun = (Get-ItemProperty -LiteralPath $runKey).PSObject.Properties['DearPing']
$originalValue = if ($originalRun) { [string]$originalRun.Value } else { $null }
$realState = Join-Path $env:APPDATA 'DearPing/state.json'
$realHash = if (Test-Path -LiteralPath $realState) { (Get-FileHash -LiteralPath $realState).Hash } else { $null }
$qaProcess = $null
$qaReport = [ordered]@{version=$Version}
# Pre-existing isolated state avoids first-launch changes to the user's real startup preference.
$qaStateDirectory = Join-Path $qaArtifacts 'native-profile/roaming/DearPing'
New-Item -ItemType Directory -Force -Path $qaStateDirectory | Out-Null
$qaState = @{schema_version=1; profile=@{device_id=[guid]::NewGuid().ToString();display_name='Installed QA';avatar_id='girl_warm';custom_avatar_url=$null;friend_code=''};contacts=@();reminders=@();instant_pings=@();history=@();sync_settings=@{enabled=$false;broker_host='127.0.0.1';broker_port=1883;use_tls=$false;username=$null;password=$null};autostart_enabled=$false;preferences=@{theme_mode='system';language='zh-CN';dnd_enabled=$true;auto_expand_popup=$true;hide_popup_when_screen_sharing=$true;auto_download_updates=$false}}
$qaState | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $qaStateDirectory 'state.json') -Encoding utf8
function Install-QA {
  $p = Start-Process -FilePath $qaSetup -ArgumentList @('/S', ('/D=' + $qaInstall)) -WindowStyle Hidden -PassThru -Wait
  if ($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $qaExe)) { throw "Installer failed: $($p.ExitCode)" }
}
function Uninstall-QA {
  $uninstaller = Join-Path $qaInstall 'uninstall.exe'
  if (!(Test-Path -LiteralPath $uninstaller)) { throw 'Missing uninstaller' }
  $p = Start-Process -FilePath $uninstaller -ArgumentList '/S' -WindowStyle Hidden -PassThru -Wait
  for ($i=0; $i -lt 50 -and (Test-Path -LiteralPath $qaExe); $i++) { Start-Sleep -Milliseconds 200 }
  if (Test-Path -LiteralPath $qaExe) { throw "Uninstall did not remove executable: $($p.ExitCode)" }
}
try {
  Install-QA
  $qaReport.installerExit = 0
  # Tauri patches its bundle marker while packaging, then restores the target binary.
  $installedBytes = [IO.File]::ReadAllBytes($qaExe)
  $installedNormalized = [Text.Encoding]::Latin1.GetString($installedBytes).Replace('__TAURI_BUNDLE_TYPE_VAR_NSS','__TAURI_BUNDLE_TYPE_VAR_UNK')
  $normalizedHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::Latin1.GetBytes($installedNormalized)))
  $buildNormalized = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes((Join-Path $qaRoot 'windows/src-tauri/target/release/DearPing.exe'))).Replace('__TAURI_BUNDLE_TYPE_VAR_NSS','__TAURI_BUNDLE_TYPE_VAR_UNK')
  $buildNormalizedHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::Latin1.GetBytes($buildNormalized)))
  $qaReport.installedExeMatchesBuild = $normalizedHash -eq $buildNormalizedHash
  $qaReport.expectedBundleMarkerOnly = 'UNK -> NSS'
  if (!$qaReport.installedExeMatchesBuild) { throw 'Installed exe differs from built exe' }
  $startInfo = [Diagnostics.ProcessStartInfo]::new($qaExe)
  $startInfo.UseShellExecute = $false
  $startInfo.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
  $startInfo.Environment['APPDATA'] = Join-Path $qaArtifacts 'native-profile/roaming'
  $startInfo.Environment['LOCALAPPDATA'] = Join-Path $qaArtifacts 'native-profile/local'
  $startInfo.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $qaArtifacts 'native-profile/webview'
  if (!(Test-Path -LiteralPath (Join-Path $startInfo.Environment['APPDATA'] 'DearPing/state.json'))) { throw 'Missing isolated existing state' }
  $qaProcess = [Diagnostics.Process]::Start($startInfo)
  $samples = @()
  foreach ($checkpoint in 1..3) {
    Start-Sleep -Seconds 10
    $qaProcess.Refresh()
    if ($qaProcess.HasExited) { throw "Native process exited: $($qaProcess.ExitCode)" }
    $samples += [pscustomobject]@{Seconds=$checkpoint*10;WorkingSetBytes=$qaProcess.WorkingSet64;Handles=$qaProcess.HandleCount;Responding=$qaProcess.Responding}
  }
  $qaReport.nativeProcessSamples = $samples
  $second = [Diagnostics.Process]::Start($startInfo)
  if (!$second.WaitForExit(10000)) { $second.Kill(); throw 'Duplicate process did not exit' }
  $qaReport.duplicateInstanceExit = $second.ExitCode
  $qaProcess.Refresh()
  $qaReport.primaryStillAlive = !$qaProcess.HasExited
  $qaReport.isolatedStateValid = $null -ne (Get-Content -Raw -LiteralPath (Join-Path $startInfo.Environment['APPDATA'] 'DearPing/state.json') | ConvertFrom-Json)
  if (!$qaProcess.HasExited -and $qaProcess.MainModule.FileName -eq $qaExe) { $qaProcess.Kill(); $qaProcess.WaitForExit() }
  $qaProcess = $null
  Set-ItemProperty -LiteralPath $runKey -Name 'DearPing' -Value ('"' + $qaExe + '"')
  Uninstall-QA
  $qaReport.uninstallRemovesOwnedAutostart = $null -eq (Get-ItemProperty -LiteralPath $runKey).PSObject.Properties['DearPing']
  if (!$qaReport.uninstallRemovesOwnedAutostart) { throw 'Uninstall kept own autostart entry' }
  Install-QA
  $sentinel = '"C:\DearPing-QA-portable\DearPing.exe"'
  Set-ItemProperty -LiteralPath $runKey -Name 'DearPing' -Value $sentinel
  Uninstall-QA
  $qaReport.uninstallKeepsOtherAutostart = (Get-ItemPropertyValue -LiteralPath $runKey -Name 'DearPing') -eq $sentinel
  if (!$qaReport.uninstallKeepsOtherAutostart) { throw 'Uninstall removed another installation autostart' }
  $qaReport.retainsAppData = Test-Path -LiteralPath (Join-Path $startInfo.Environment['APPDATA'] 'DearPing/state.json')
  $qaReport.installerSignature = [string](Get-AuthenticodeSignature -LiteralPath $qaSetup).Status
} finally {
  if ($qaProcess -and !$qaProcess.HasExited -and $qaProcess.MainModule.FileName -eq $qaExe) { $qaProcess.Kill(); $qaProcess.WaitForExit() }
  if ($null -eq $originalValue) { Remove-ItemProperty -LiteralPath $runKey -Name 'DearPing' -ErrorAction SilentlyContinue }
  else { Set-ItemProperty -LiteralPath $runKey -Name 'DearPing' -Value $originalValue }
  $restoredRun = (Get-ItemProperty -LiteralPath $runKey).PSObject.Properties['DearPing']
  $qaReport.originalAutostartRestored = if ($null -eq $originalValue) { $null -eq $restoredRun } else { $restoredRun.Value -eq $originalValue }
  $afterRealHash = if (Test-Path -LiteralPath $realState) { (Get-FileHash -LiteralPath $realState).Hash } else { $null }
  $qaReport.realUserStateUnchanged = $realHash -eq $afterRealHash
  $qaReport | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $qaArtifacts 'native-acceptance.json') -Encoding utf8
}
$qaReport | ConvertTo-Json -Depth 8

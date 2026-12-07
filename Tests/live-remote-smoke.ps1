param([switch]$ProviderActions,[switch]$ProviderQuestions)
$ErrorActionPreference='Stop'
$root=Join-Path $env:TEMP ('T3Notch-isolated-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start();$port=$listener.LocalEndpoint.Port;$listener.Stop()
$server=$null
try {
  $env:T3NOTCH_TEST_REMOTE_PORT=[string]$port
  $args='/d /s /c "t3 serve --base-dir ""'+$root+'"" --host 127.0.0.1 --port '+$port+' --no-browser"'
  $server=Start-Process cmd.exe -ArgumentList $args -RedirectStandardOutput (Join-Path $root 'stdout.log') -RedirectStandardError (Join-Path $root 'stderr.log') -WindowStyle Hidden -PassThru
  $ready=$false
  for($i=0;$i -lt 30;$i++){
    try{$r=Invoke-RestMethod -Uri "http://127.0.0.1:$port/.well-known/t3/environment" -TimeoutSec 2;if($r.environmentId){$ready=$true;break}}catch{}
    if($server.HasExited){break};Start-Sleep -Milliseconds 500
  }
  if(!$ready){throw 'Isolated T3 Code server did not start.'}
  Write-Output 'ISOLATED_SERVER_READY'
  $workspace=Join-Path $root 'workspace'
  New-Item -ItemType Directory -Path $workspace | Out-Null
  $add='t3 project add --base-dir "'+$root+'" --title "T3Notch smoke test" "'+$workspace+'" 2>nul'
  $null=& cmd.exe /d /s /c $add
  if($LASTEXITCODE -ne 0){throw 'Could not create isolated test project.'}
  $command='t3 auth pairing create --base-dir "'+$root+'" --scope orchestration:read --scope orchestration:operate --ttl 5m --label T3Notch-smoke --json 2>nul'
  $raw=(& cmd.exe /d /s /c $command | Out-String)
  if($LASTEXITCODE -ne 0){throw 'Could not issue isolated pairing token.'}
  $start=$raw.IndexOf('{');if($start -lt 0){throw 'Pairing JSON not found.'}
  $obj=$raw.Substring($start)|ConvertFrom-Json
  $token=$obj.credential
  if(!$token){$token=$obj.token}
  if(!$token){$token=$obj.pairingToken}
  if(!$token -or $token -isnot [string]){throw ('Unexpected pairing response fields: '+($obj.PSObject.Properties.Name -join ', '))}
  $env:T3NOTCH_TEST_PAIR_CODE=$token
  if($ProviderActions){
    $env:T3NOTCH_TEST_PROVIDER_ROOT=$root
    $env:T3NOTCH_TEST_PROVIDER_WORKSPACE=$workspace
  }
  if($ProviderQuestions){$env:T3NOTCH_TEST_PROVIDER_QUESTIONS='1'}
  cargo test --locked --manifest-path src-tauri/Cargo.toml live_isolated_remote_pairing
  if($LASTEXITCODE -ne 0){throw 'Isolated remote smoke test failed.'}
}finally{
  Remove-Item Env:T3NOTCH_TEST_REMOTE_PORT,Env:T3NOTCH_TEST_PAIR_CODE,Env:T3NOTCH_TEST_PROVIDER_ROOT,Env:T3NOTCH_TEST_PROVIDER_WORKSPACE,Env:T3NOTCH_TEST_PROVIDER_QUESTIONS -ErrorAction SilentlyContinue
  if($server -and !$server.HasExited){Start-Process taskkill.exe -ArgumentList @('/PID',$server.Id,'/T','/F') -RedirectStandardOutput (Join-Path $root 'cleanup-out.log') -RedirectStandardError (Join-Path $root 'cleanup-err.log') -Wait -WindowStyle Hidden}
  Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}

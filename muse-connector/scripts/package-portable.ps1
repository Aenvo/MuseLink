[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ConnectorExe,
    [Parameter(Mandatory)][string]$Destination,
    [string]$DownloadDirectory,
    [string]$NsisDestination,
    [string]$SignatureDestination
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$repoRoot = Split-Path -Parent $project
$license = Join-Path $repoRoot 'LICENSE'
$notices = Join-Path $repoRoot 'THIRD_PARTY_NOTICES.md'
$connector = Get-Item -LiteralPath $ConnectorExe
if ($connector.PSIsContainer -or $connector.Extension -ne '.exe') {
    throw 'ConnectorExe must be a built Windows executable.'
}
$destinationPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if (Test-Path -LiteralPath $destinationPath) { throw 'Destination already exists.' }
if ($NsisDestination) {
    $nsisPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($NsisDestination)
    if ([IO.Path]::GetExtension($nsisPath) -ne '.exe') { throw 'NSIS destination must end in .exe.' }
    if (Test-Path -LiteralPath $nsisPath) { throw 'NSIS destination already exists.' }
}
if ($SignatureDestination) {
    if (-not $NsisDestination) { throw 'SignatureDestination requires NsisDestination.' }
    $sigPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($SignatureDestination)
    if ([IO.Path]::GetExtension($sigPath) -ne '.sig') { throw 'Signature destination must end in .sig.' }
    if (Test-Path -LiteralPath $sigPath) { throw 'Signature destination already exists.' }
}
$cleanupDownload = $false
if (-not $DownloadDirectory) {
    $DownloadDirectory = Join-Path ([IO.Path]::GetTempPath()) ('muse-voidtools-' + [Guid]::NewGuid().ToString('N'))
    $cleanupDownload = $true
}
$downloadPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DownloadDirectory)
$null = [IO.Directory]::CreateDirectory($downloadPath)

function Get-VerifiedDownload([string]$Name, [string]$Sha256, [string]$Url = "https://www.voidtools.com/$Name") {
    $file = Join-Path $downloadPath $Name
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        Invoke-WebRequest -Uri $Url -OutFile $file
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $Sha256) {
        throw "SHA256 verification failed for $Name."
    }
    $file
}

$stage = Join-Path ([IO.Path]::GetTempPath()) ('muse-portable-stage-' + [Guid]::NewGuid().ToString('N'))
$nsisTarget = $null
try {
    $engine = Get-VerifiedDownload 'Everything-1.4.1.1032.x64.zip' '698df475ec44e638f66f1b6a32d28fea613cec78d3b6310e6abe53431eeb940c'
    $client = Get-VerifiedDownload 'ES-1.1.1.40.x64.zip' 'A4E0F429C03F7B768CF777AD25A55C10C1B82FF06D5CAE4AC52925B7B19B16EC'
    $vendor = Join-Path $stage 'everything'
    $null = [IO.Directory]::CreateDirectory($vendor)
    Expand-Archive -LiteralPath $engine -DestinationPath $vendor
    Expand-Archive -LiteralPath $client -DestinationPath $vendor
    foreach ($binary in @('Everything.exe', 'es.exe')) {
        $signature = Get-AuthenticodeSignature -FilePath (Join-Path $vendor $binary)
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|, )O=voidtools PTY LTD(?:,|$)') {
            throw "Publisher verification failed for $binary."
        }
    }
    Invoke-WebRequest -Uri 'https://www.voidtools.com/License.txt' -OutFile (Join-Path $vendor 'Everything-License.txt')
    Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/voidtools/ES/main/LICENSE' -OutFile (Join-Path $vendor 'ES-License.txt')
    $desktopEngines = Join-Path $stage 'desktop-engines'
    $null = [IO.Directory]::CreateDirectory($desktopEngines)
    $agentDesktopSource = 'https://github.com/vercel-labs/agent-desktop/releases/download/v1.4.0'
    $agentDesktopName = 'agent-desktop-v1.4.0-x86_64-pc-windows-msvc.tar.gz'
    $agentDesktop = Get-VerifiedDownload $agentDesktopName 'D06458D3780FF3E39816940D863E3E81CB3B5150CE35D9DA482B36F0F832DCAD' "$agentDesktopSource/$agentDesktopName"
    tar.exe -xf $agentDesktop -C $desktopEngines agent-desktop.exe
    if ($LASTEXITCODE -ne 0) { throw 'Could not extract agent-desktop.' }
    Move-Item -LiteralPath (Join-Path $desktopEngines 'agent-desktop.exe') -Destination (Join-Path $desktopEngines 'agent-desktop-win32-x64.exe')

    $cuaSource = 'https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.73.6'
    $cuaName = 'cua-driver-rs-0.73.6-windows-x86_64-binary.zip'
    $cua = Get-VerifiedDownload $cuaName '35E4C00552B92A247143D79BAC7E4FD6E7FD3004CB5CFC9F40D65D8DA2D4E0EB' "$cuaSource/$cuaName"
    tar.exe -xf $cua -C $desktopEngines cua-driver.exe cua-driver-uia.exe
    if ($LASTEXITCODE -ne 0) { throw 'Could not extract Cua Driver.' }

    $agentLicense = Get-VerifiedDownload 'agent-desktop-LICENSE.txt' 'CFC7749B96F63BD31C3C42B5C471BF756814053E847C10F3EB003417BC523D30' 'https://raw.githubusercontent.com/vercel-labs/agent-desktop/v1.4.0/LICENSE'
    $cuaLicense = Get-VerifiedDownload 'cua-driver-LICENSE.txt' 'C0779290C1D4783169AA3DBFB55FEB505E563EF8A004BBF55298CEFFCFBDA8D9' 'https://raw.githubusercontent.com/trycua/cua/cua-driver-rs-v0.73.6/LICENSE.md'
    Copy-Item -LiteralPath $agentLicense,$cuaLicense -Destination $desktopEngines

    Copy-Item -LiteralPath $connector.FullName -Destination (Join-Path $stage 'muse-connector.exe')

    if ($NsisDestination) {
        $tauri = Join-Path $project 'src-tauri'
        $targetRelative = 'target/muse-nsis-' + [Guid]::NewGuid().ToString('N')
        $nsisTarget = Join-Path $tauri $targetRelative
        $null = [IO.Directory]::CreateDirectory($nsisTarget)
        $resources = @{}
        foreach ($directory in @($vendor, $desktopEngines)) {
            $name = Split-Path -Leaf $directory
            Copy-Item -LiteralPath $directory -Destination $nsisTarget -Recurse
            Get-ChildItem -LiteralPath $directory -File | ForEach-Object {
                $resources["$targetRelative/$name/$($_.Name)"] = "$name/$($_.Name)"
            }
        }
        Copy-Item -LiteralPath $license -Destination $nsisTarget
        $resources["$targetRelative/LICENSE"] = 'LICENSE'
        Copy-Item -LiteralPath $notices -Destination $nsisTarget
        $resources["$targetRelative/THIRD_PARTY_NOTICES.md"] = 'THIRD_PARTY_NOTICES.md'
        $release = Join-Path $nsisTarget 'release'
        $null = [IO.Directory]::CreateDirectory($release)
        Copy-Item -LiteralPath $connector.FullName -Destination (Join-Path $release 'muse-connector.exe')
        $bundleConfig = Join-Path $nsisTarget 'resources.json'
        $bundle = @{ resources = $resources; createUpdaterArtifacts = [bool]$SignatureDestination }
        [IO.File]::WriteAllText($bundleConfig, (@{ bundle = $bundle } | ConvertTo-Json -Depth 4))
        $toolPaths = Get-Command cargo.exe,pnpm.cmd,node.exe | ForEach-Object { Split-Path -Parent $_.Source }
        $previousTarget = $env:CARGO_TARGET_DIR
        $previousPath = $env:Path
        try {
            $env:CARGO_TARGET_DIR = $nsisTarget
            $env:Path = (($toolPaths | Select-Object -Unique) -join ';') + ';' + $previousPath
            pnpm -C $project tauri bundle --bundles nsis --config $bundleConfig --ci
            if ($LASTEXITCODE -ne 0) { throw 'NSIS bundling failed.' }
            $installer = @(Get-ChildItem -LiteralPath (Join-Path $release 'bundle/nsis') -Filter '*.exe' -File)
            if ($installer.Count -ne 1) { throw 'Expected one NSIS installer.' }
            if (Test-Path -LiteralPath $nsisPath) { throw 'NSIS destination already exists.' }
            $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $nsisPath))
            Copy-Item -LiteralPath $installer[0].FullName -Destination $nsisPath
            if ($SignatureDestination) {
                $signatureFile = "$($installer[0].FullName).sig"
                if (-not (Test-Path -LiteralPath $signatureFile -PathType Leaf)) {
                    throw "Updater signature missing: $signatureFile (set TAURI_SIGNING_PRIVATE_KEY before bundling)."
                }
                if (Test-Path -LiteralPath $sigPath) { throw 'Signature destination already exists.' }
                $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $sigPath))
                Copy-Item -LiteralPath $signatureFile -Destination $sigPath
            }
        } finally {
            $env:CARGO_TARGET_DIR = $previousTarget
            $env:Path = $previousPath
        }
    }

    if (Test-Path -LiteralPath $destinationPath) { throw 'Destination already exists.' }
    $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $destinationPath))
    $null = [IO.Directory]::CreateDirectory($destinationPath)
    Copy-Item -LiteralPath (Join-Path $stage 'muse-connector.exe') -Destination $destinationPath
    Copy-Item -LiteralPath $vendor,$desktopEngines -Destination $destinationPath -Recurse
    Copy-Item -LiteralPath $license -Destination $destinationPath
    Copy-Item -LiteralPath $notices -Destination $destinationPath
    Get-Item -LiteralPath $destinationPath
} finally {
    foreach ($cleanupPath in @($stage, $nsisTarget, $(if ($cleanupDownload) { $downloadPath }))) {
        if ($cleanupPath -and (Test-Path -LiteralPath $cleanupPath)) {
            Remove-Item -LiteralPath $cleanupPath -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

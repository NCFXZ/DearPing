param([Parameter(Mandatory = $true)][string]$ArchivePath)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$outputRoot = [System.IO.Path]::GetFullPath((Join-Path $repoRoot 'shared\ui\src\assets\avatars\svg-companions'))
if (-not $outputRoot.StartsWith($repoRoot + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Output must stay in the repository.' }
New-Item -ItemType Directory -Path $outputRoot -Force | Out-Null
$encoding = New-Object System.Text.UTF8Encoding($false)
$archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $ArchivePath).Path)
function Read-ArchiveText([string]$name) {
    $entry = $archive.GetEntry($name)
    if (-not $entry) { throw "Missing asset: $name" }
    $reader = New-Object System.IO.StreamReader($entry.Open())
    try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
}
function Write-Scene([string]$source, [string]$destination, [bool]$mirrored, [string]$viewBox) {
    if ($source -match '<!DOCTYPE|<!ENTITY|<script|<foreignObject|<image|\bhref\s*=|\bon\w+\s*=|url\s*\(') { throw 'SVG must contain self-contained vector paths only.' }
    $document = New-Object System.Xml.XmlDocument
    $document.XmlResolver = $null
    $document.LoadXml($source)
    foreach ($element in $document.SelectNodes('//*')) {
        if ($element.LocalName -notin @('svg','title','desc','g','path','animate')) { throw "Unexpected SVG element: $($element.LocalName)" }
    }
    $root = $document.DocumentElement
    if ($root.GetAttribute('viewBox') -ne '0 0 640 580') { throw 'Unexpected source canvas.' }
    $root.SetAttribute('data-mirrored', $mirrored.ToString().ToLowerInvariant())
    if ($mirrored) {
        $wrapper = $document.CreateElement('g', 'http://www.w3.org/2000/svg')
        $wrapper.SetAttribute('transform', 'translate(640 0) scale(-1 1)')
        foreach ($child in @($root.ChildNodes)) {
            if ($child.LocalName -in @('g','path')) { $null = $wrapper.AppendChild($child) }
        }
        $null = $root.AppendChild($wrapper)
    }
    $root.SetAttribute('width', '640')
    $root.SetAttribute('height', '640')
    $root.SetAttribute('viewBox', $viewBox)
    [System.IO.File]::WriteAllText($destination, $document.OuterXml, $encoding)
    return $document
}
try {
    $sourceManifest = (Read-ArchiveText 'manifest.json') | ConvertFrom-Json
    $specs = @(
        @{ id='xiaobai'; source='xiaobai'; state='idle'; frames=142; mirrored=$false; viewBox='117 117 330 330' },
        @{ id='xiaobai'; source='xiaobai'; state='received'; frames=182; mirrored=$true; viewBox='147 62 428 428' },
        @{ id='xiaojinmao'; source='xiaojimao'; state='idle'; frames=124; mirrored=$true; viewBox='164 123 340 340' },
        @{ id='xiaojinmao'; source='xiaojimao'; state='received'; frames=168; mirrored=$false; viewBox='159 73 393 393' }
    )
    $clips = foreach ($spec in $specs) {
        $sourceId = "$($spec.source)-$($spec.state)"
        $sourceName = "animated/$sourceId.svg"
        $source = Read-ArchiveText $sourceName
        $expected = $sourceManifest.groups | Where-Object { $_.id -eq $sourceId }
        $sourceHash = [Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData($encoding.GetBytes($source))).ToLowerInvariant()
        if ($sourceHash -ne $expected.sha256) { throw "Source hash mismatch: $sourceId" }
        $fileName = "$($spec.id)-$($spec.state).svg"
        $filePath = Join-Path $outputRoot $fileName
        $doc = Write-Scene $source $filePath $spec.mirrored $spec.viewBox
        $frameGroups = @($doc.SelectNodes('//*[@data-frame]'))
        if ($frameGroups.Count -ne $spec.frames) { throw "Wrong frame count: $sourceId" }
        for ($i = 0; $i -lt $frameGroups.Count; $i++) {
            if ($frameGroups[$i].GetAttribute('data-frame') -ne "$i") { throw "Missing frame $i in $sourceId" }
        }
        $stillName = "$($spec.id)-$($spec.state)-still.svg"
        $null = Write-Scene (Read-ArchiveText "frames/$sourceId/0000.svg") (Join-Path $outputRoot $stillName) $spec.mirrored $spec.viewBox
        [ordered]@{ id=$spec.id; state=$spec.state; file=$fileName; still=$stillName; source=$sourceName; sourceSha256=$sourceHash; sha256=(Get-FileHash -LiteralPath $filePath -Algorithm SHA256).Hash.ToLowerInvariant(); frames=$spec.frames; fps=60; durationSeconds=$spec.frames/60.0; loop=$true; mirrored=$spec.mirrored; viewBox=@($spec.viewBox.Split(' ') | ForEach-Object { [int]$_ }); bytes=(Get-Item -LiteralPath $filePath).Length }
    }
    $manifest = [ordered]@{ version=2; imported='2026-12-02'; sourceArchive=[System.IO.Path]::GetFileName($ArchivePath); sourceArchiveSha256=(Get-FileHash -LiteralPath $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant(); sourceCanvas=@(640,580); canvas=@(640,640); characters=@('xiaobai','xiaojinmao'); activeStates=@('idle','received'); clips=@($clips) }
    [System.IO.File]::WriteAllText((Join-Path $outputRoot 'manifest.json'), ($manifest | ConvertTo-Json -Depth 8), $encoding)
    $clips | ForEach-Object { [pscustomobject]$_ } | Select-Object id,state,frames,fps,mirrored,bytes | Format-Table -AutoSize
} finally { $archive.Dispose() }

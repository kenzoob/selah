# Fabrique Selah-Setup : un seul fichier a donner aux gens.
#
#   powershell -ExecutionPolicy Bypass -File installateur\fabriquer.ps1
#
# -Base X          le zip Windows d'une version deja sortie (loops, licences).
#                  Sans rien, il est pris sur GitHub.
# -Loops X         un dossier de .wav a mettre a la place des loops du zip.
# -SansRecompiler  garde le Selah.exe du zip au lieu de recompiler.
param([string]$Base, [string]$Loops, [switch]$SansRecompiler)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$depot = Split-Path $PSScriptRoot
$version = [regex]::Match([IO.File]::ReadAllText("$depot\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
if ($Base) { $Base = (Resolve-Path $Base).Path }
if ($Loops) { $Loops = (Resolve-Path $Loops).Path }
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = "$depot\target" }
$sortie = "$depot\target\installateur"
New-Item -ItemType Directory -Force $sortie | Out-Null

function Compiler($dossier) {
    Push-Location $dossier
    cargo build --release --locked
    $code = $LASTEXITCODE
    Pop-Location
    if ($code) { throw "La compilation a echoue dans $dossier" }
}
if (-not $SansRecompiler) { Compiler $depot }
Compiler $PSScriptRoot

if (-not $Base) {
    $lien = (Invoke-RestMethod https://api.github.com/repos/kenzoob/selah/releases/latest).assets | Where-Object name -like 'Selah-*-windows.zip' | Select-Object -First 1
    $Base = "$sortie\base-$($lien.name)"
    if (-not (Test-Path $Base) -or (Get-Item $Base).Length -ne $lien.size) {
        curl.exe -fL -o $Base $lien.browser_download_url
        if ($LASTEXITCODE) { throw 'Le zip de base ne se telecharge pas.' }
    }
}

# Le zip de la version : celui de base, avec ce qui a change.
$zip = "$sortie\Selah-$version-windows.zip"
if ($zip -eq $Base) { throw 'Le zip de base est celui que je dois ecrire. Deplace-le.' }
Copy-Item $Base $zip -Force
$neuf = @{ 'LICENSE.txt' = "$depot\LICENSE"; 'SOUNDS.md' = "$depot\SOUNDS.md"; "Selah - mode d'emploi.pdf" = "$depot\docs\mode-d-emploi.pdf" }
if (-not $SansRecompiler) { $neuf['Selah.exe'] = "$env:CARGO_TARGET_DIR\release\selah.exe" }
$z = [IO.Compression.ZipFile]::Open($zip, 'Update')
try {
    if ($Loops) {
        foreach ($e in @($z.Entries | Where-Object FullName -like 'Loops/*')) { $e.Delete() }
        foreach ($f in Get-ChildItem $Loops -Filter *.wav) { $neuf["Loops/$($f.Name)"] = $f.FullName }
    }
    # Les licences du zip, plus celles des briques du setup.
    $utf8 = New-Object Text.UTF8Encoding $false
    $e = $z.GetEntry('LICENCES-TIERCES.txt')
    $r = New-Object IO.StreamReader($e.Open(), $utf8)
    $texte = $r.ReadToEnd()
    $r.Dispose()
    $coupe = $texte.IndexOf('The Selah setup also uses')
    if ($coupe -ge 0) { $texte = $texte.Substring(0, $coupe) }
    $tierces = "$sortie\LICENCES-TIERCES.txt"
    [IO.File]::WriteAllText($tierces, $texte.TrimEnd() + "`n`n" + [IO.File]::ReadAllText("$PSScriptRoot\licences.txt", $utf8), $utf8)
    $neuf['LICENCES-TIERCES.txt'] = $tierces
    foreach ($n in $neuf.Keys) {
        $e = $z.GetEntry($n)
        if ($e) { $e.Delete() }
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $neuf[$n], $n)
    }
} finally { $z.Dispose() }

# L'installateur, puis ce zip colle a la suite.
$setup = "$sortie\Selah-Setup-$version.exe"
$o = [IO.File]::Create($setup)
try {
    foreach ($p in "$env:CARGO_TARGET_DIR\release\selah-setup.exe", $zip) {
        $i = [IO.File]::OpenRead($p)
        $i.CopyTo($o)
        $i.Dispose()
    }
} finally { $o.Dispose() }
"Pret : $setup ({0:N0} Mo)" -f ((Get-Item $setup).Length / 1MB)

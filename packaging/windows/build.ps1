# Run with Windows PowerShell 5.1 or PowerShell 7 from any directory.
$ErrorActionPreference = 'Stop'
$oldEncoding = [Console]::OutputEncoding
Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    # Cargo emits UTF-8 JSON even on Windows with a different console code page.
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $platform = 'x86_64-pc-windows-msvc'
    if ((rustc -vV) -notcontains "host: $platform") {
        throw "Use the $platform Rust toolchain."
    }

    $work = 'target\packaging'
    New-Item -Force -ItemType Directory -Path $work, 'target\dist' | Out-Null

    # Use the portable NSIS release. No global installation or administrator rights.
    $nsis = 'nsis-3.13'
    $zip = "$work\$nsis.zip"
    $hash = 'BA63DFFC4410EE89193E1CB5A41989991BD77C61068DA17E3156D136B7B0B3D8'
    if (!(Test-Path -LiteralPath $zip)) {
        curl.exe -fSL --retry 2 --proto '=https' -o "$zip.part" "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/$nsis.zip"
        if ($LASTEXITCODE) { throw 'NSIS download failed.' }
        Move-Item -LiteralPath "$zip.part" -Destination $zip
    }
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $hash) {
        throw "Unexpected NSIS checksum. Check $zip before retrying."
    }
    Expand-Archive -LiteralPath $zip -DestinationPath $work -Force

    $metadata = cargo metadata --locked --format-version 1 --filter-platform $platform | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read Cargo metadata.' }
    $version = ($metadata.packages | Where-Object name -eq 'voxorb').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Expected a numeric release version: $version" }

    # Compile the Explorer icon with the Windows SDK installed with Visual Studio.
    $rc = (Get-Command rc.exe -ErrorAction SilentlyContinue).Source
    if (!$rc) {
        $sdk = Get-ItemPropertyValue 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots' KitsRoot10
        $rc = Get-ChildItem "$sdk\bin\10.*\x64\rc.exe" | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
    if (!$rc) { throw 'Install Windows SDK or run from Developer PowerShell.' }
    & $rc /nologo /d "APP_VERSION=$($version.Replace('.', ','))" /d "VERSION=$version" /fo "$work\voxorb.res" packaging\windows\voxorb.rc
    if ($LASTEXITCODE) { throw 'Windows resource compilation failed.' }

    # Cargo does not track changes inside a linker argument. Key the path by content.
    $id = (Get-FileHash "$work\voxorb.res").Hash.Substring(0, 12)
    $res = "$work\voxorb-$id.res"
    Copy-Item -LiteralPath "$work\voxorb.res" -Destination $res -Force
    $game = cargo rustc --locked --release -p voxorb --bin voxorb --message-format=json-render-diagnostics -- `
        -C target-feature=+crt-static -C link-arg=/SUBSYSTEM:WINDOWS `
        -C link-arg=/ENTRY:mainCRTStartup -C "link-arg=$res" |
        ConvertFrom-Json | Where-Object { $_.executable -and $_.target.name -eq 'voxorb' }
    if ($LASTEXITCODE -or !$game) { throw 'Game build failed.' }
    Copy-Item -LiteralPath $game.executable -Destination "$work\voxorb.exe" -Force

    # Include the actual working sources, even if there are uncommitted changes.
    tar.exe -a -cf "$work\source.zip" Cargo.toml Cargo.lock LICENSE README.md build-windows.cmd `
        crates/voxorb/Cargo.toml crates/voxorb/src crates/voxorb/assets `
        crates/voxorb_core/Cargo.toml crates/voxorb_core/src crates/voxorb_core/tests packaging/windows
    if ($LASTEXITCODE) { throw 'Source archive failed.' }

    # Collect the license notices shipped in the Windows dependency crates.
    & {
        foreach ($pkg in $metadata.packages) {
            if (!$pkg.source) { continue }
            "=== $($pkg.name) $($pkg.version) | $($pkg.license) ==="
            $dir = Split-Path -Parent $pkg.manifest_path
            $files = Get-ChildItem -LiteralPath $dir -File | Where-Object Name -Match '^(LICENSE|LICENCE|NOTICE|COPYING|COPYRIGHT)'
            if ($pkg.name -eq 'epaint_default_fonts') { $files = Get-ChildItem "$dir\fonts\*.txt" }
            foreach ($file in $files) { Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8 }
            ''
        }
    } | Set-Content -LiteralPath "$work\THIRD-PARTY.txt" -Encoding UTF8

    & "$work\$nsis\Bin\makensis.exe" /V2 /WX /INPUTCHARSET UTF8 "/DVERSION=$version" packaging\windows\voxorb.nsi
    if ($LASTEXITCODE) { throw 'Installer build failed.' }
    $setup = Get-Item "target\dist\Voxorb-$version-Windows-x64-Setup.exe"
    Write-Host "Installer: $($setup.FullName)"
    Write-Host "SHA256:    $((Get-FileHash -LiteralPath $setup.FullName).Hash)"
} finally {
    [Console]::OutputEncoding = $oldEncoding
    Pop-Location
}

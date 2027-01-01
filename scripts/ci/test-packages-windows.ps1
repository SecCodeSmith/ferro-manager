<#
Installs the packages on this computer with Windows, starts the apps and removes everything again.

  scripts/ci/test-packages-windows.ps1 -Folder FOLDER [-Pictures FOLDER]

It changes the Start menu, the list of apps and PATH of the person, and puts PATH back. Run it
only on a computer where Ferro is not installed.
#>
param(
    [Parameter(Mandatory)] [string] $Folder,
    [string] $Pictures = 'pictures'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$setup = (Get-Item (Join-Path $Folder 'ferro-*-x86_64-setup.exe')).FullName
$archive = (Get-Item (Join-Path $Folder 'ferro-console-*-x86_64-windows.zip')).FullName
$version = (Split-Path $setup -Leaf) -replace '^ferro-(.*)-x86_64-setup\.exe$', '$1'
$work = Join-Path ([IO.Path]::GetTempPath()) "ferro-$PID"
$installed = Join-Path $env:LOCALAPPDATA 'Programs\Ferro'
$key = 'HKCU:\Software\Ferro'
$appsKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Ferro'
$links = 'Ferro.lnk', 'Ferro in the terminal.lnk' |
    ForEach-Object { Join-Path ([Environment]::GetFolderPath('Programs')) $_ }
$documents = 'LICENSE', 'README.md', 'RELEASE-NOTES.md', 'LICENSES-OF-LIBRARIES.txt'
New-Item -ItemType Directory -Force $work, $Pictures | Out-Null
$Pictures = (Get-Item $Pictures).FullName

function Assert([bool] $fine, [string] $what) {
    if (-not $fine) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}

# Runs a program to its end and returns its exit code.
function Invoke-Program([string] $file, [string] $options) {
    $process = Start-Process $file $options -PassThru
    $null = $process.Handle # Without it there is no exit code.
    if (-not $process.WaitForExit(180000)) { $process.Kill(); throw "$file does not end" }
    $process.ExitCode
}

# The uninstaller goes on in a copy of itself, so its end says nothing.
function Remove-Ferro([string] $from) {
    Invoke-Program "$from\uninstall.exe" '/S' | Out-Null
    for ($i = 0; (Test-Path "$from\uninstall.exe") -or (Test-Path $appsKey); $i++) {
        if ($i -gt 60) { throw "$from was not removed" }
        Start-Sleep 1
    }
    Start-Sleep 1
}

# PATH exactly as it is stored.
function Get-StoredPath {
    (Get-Item HKCU:\Environment).GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
}

function Save-Picture([string] $name) {
    try {
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $size = [Windows.Forms.SystemInformation]::VirtualScreen
        $picture = [Drawing.Bitmap]::new($size.Width, $size.Height)
        [Drawing.Graphics]::FromImage($picture).CopyFromScreen($size.Location, [Drawing.Point]::Empty, $size.Size)
        $picture.Save("$Pictures\$name.png")
    } catch {
        Write-Host "::warning::There is no picture of the screen: $_"
    }
}

# The programs may find nothing that only this computer has.
$env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
$before = Get-StoredPath
Assert (-not (Test-Path $appsKey)) 'Ferro is not installed yet'

Write-Host "`n== The archive for the terminal"
Expand-Archive $archive "$work\archive"
$root = "$work\archive\ferro-console-$version-x86_64-windows"
foreach ($name in $documents) { Assert ((Get-Item "$root\$name").Length -gt 0) "it has $name" }
Assert ((& "$root\ferro-console.exe" --version | Out-String).Contains("Ferro $version,")) 'ferro-console starts'

Write-Host "`n== Install"
Assert ((Invoke-Program $setup '/S /PATH') -eq 0) 'the installer works'
foreach ($name in $documents + 'LICENSES-OF-GTK.txt', 'vcruntime140.dll', 'vcruntime140_1.dll') {
    Assert ((Get-Item "$installed\$name").Length -gt 0) "it brings $name"
}
foreach ($link in $links) { Assert (Test-Path $link) "the Start menu has $(Split-Path $link -Leaf)" }
$entry = Get-ItemProperty $appsKey
Assert ($entry.DisplayVersion -eq $version -and $entry.Publisher -eq 'SecCodeSmith') 'the list of apps has Ferro'
Assert ((Get-StoredPath).Split(';') -contains "$installed\bin") 'PATH has ferro-console'
foreach ($app in "$installed\ferro.exe", "$installed\bin\ferro-console.exe") {
    Assert ((& $app --version | Out-String).Contains("Ferro $version,")) "$app starts"
    $info = (Get-Item $app).VersionInfo
    Assert ($info.ProductVersion -eq $version -and $info.CompanyName -eq 'SecCodeSmith') 'it has its version inside'
}

Write-Host "`n== The desktop app"
$ferro = Start-Process "$installed\ferro.exe" -PassThru
$null = $ferro.Handle
for ($i = 0; $i -lt 60 -and -not $ferro.HasExited -and $ferro.MainWindowHandle -eq 0; $i++) {
    Start-Sleep 1
    $ferro.Refresh()
}
Start-Sleep 8
Save-Picture 'ferro'
$ferro.Refresh()
Assert (-not $ferro.HasExited) 'it stays open'
Assert ($ferro.MainWindowHandle -ne 0 -and $ferro.MainWindowTitle -eq 'Ferro') 'it has a window'
Assert ((Invoke-Program $setup '/S') -eq 2) 'nothing is installed while it runs'
Assert ((Invoke-Program "$installed\uninstall.exe" "/S _?=$installed") -eq 2) 'nothing is removed while it runs'
$ferro.CloseMainWindow() | Out-Null
Assert ($ferro.WaitForExit(20000)) 'it closes'
Assert ($ferro.ExitCode -eq 0) 'it closes without an error'

Write-Host "`n== Install over it"
$mine = "$env:LOCALAPPDATA\Ferro\mine.txt", "$env:APPDATA\Ferro\mine.txt"
foreach ($file in $mine) { New-Item -Force $file -Value 'mine' | Out-Null }
Assert ((Invoke-Program $setup '/S') -eq 0) 'the installer works again'
Assert (@((Get-StoredPath).Split(';') -eq "$installed\bin").Count -eq 1) 'PATH has ferro-console once'

Write-Host "`n== Uninstall"
Remove-Ferro $installed
foreach ($path in @($installed, $key, $appsKey) + $links) { Assert (-not (Test-Path $path)) "$path is gone" }
$after = Get-StoredPath
Assert ("$after".TrimEnd(';') -ceq "$before".TrimEnd(';')) 'PATH is as before'
foreach ($file in $mine) { Assert (Test-Path $file) "$file of the person is still there" }
Remove-Item $mine

Write-Host "`n== A folder with other files"
$other = "$work\My things"
New-Item -Force "$other\README.md" -Value 'mine' | Out-Null
Assert ((Invoke-Program $setup "/S /D=$other") -eq 2) 'a file of the person is not replaced'
Assert ((Get-Content "$other\README.md") -ceq 'mine') 'it is as before'
Rename-Item "$other\README.md" 'notes.md'
New-Item -Force "$other\share\mine.txt" -Value 'mine' | Out-Null
Assert ((Invoke-Program $setup "/S /D=$other") -eq 0) 'the installer works next to other files'
Assert ((& "$other\ferro.exe" --version | Out-String).Contains("Ferro $version,")) 'ferro starts there'
Remove-Ferro $other
$left = @(Get-ChildItem $other -Recurse -File | ForEach-Object Name | Sort-Object)
Assert (($left -join ' ') -ceq 'mine.txt notes.md') 'only the other files are left'
Remove-Item -Recurse $work

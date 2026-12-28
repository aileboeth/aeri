# 发布我们自己的 Aeri 版本（aileboeth/aeri）。软件内的自动更新读的就是这里的 Release。
#
#   powershell -File tools\release.ps1 -Notes "修了什么"            只编译、打包，不上传
#   powershell -File tools\release.ps1 -Notes "修了什么" -Publish   编译、打包，然后推送并发布
#
# 版本号 = 上游版本（Cargo.toml）+ 我们的序号，例如 0.5.1.1、0.5.1.2；默认接着上一个发布的序号。
param(
    [string]$Notes = '',
    [string]$NotesFile = '',
    [string]$Version = '',
    [switch]$Publish
)
$ErrorActionPreference = 'Stop'
$repo = 'aileboeth/aeri'
$branch = 'mine'
$root = Split-Path $PSScriptRoot
Set-Location $root

$git = (Get-Command git -ErrorAction SilentlyContinue).Source
if (-not $git) { $git = 'D:\Development\PortableGit\cmd\git.exe' }
function Invoke-Checked([string]$What, [scriptblock]$Run) {
    # 5.1 把程序写到 stderr 的进度当成错误，这里只看退出码。
    $ErrorActionPreference = 'Continue'
    & $Run
    if ($LASTEXITCODE) { throw "$What 失败（退出码 $LASTEXITCODE）" }
}

# 发布的必须是已提交的代码：GPL 要求发布的程序有对应的源码。
$head = & $git rev-parse HEAD
if ((& $git branch --show-current) -ne $branch) { throw "请先切到 $branch 分支" }
if (& $git status --porcelain) { throw '还有没提交的改动，先提交再发布' }

$base = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "([^"]+)"').Groups[1].Value
if (-not $Version) {
    $tags = Invoke-Checked '读取已发布的版本' { & $git ls-remote --tags --refs origin "v$base.*" }
    $last = $tags | ForEach-Object { if ($_ -match "refs/tags/v$([regex]::Escape($base))\.(\d+)$") { [int]$Matches[1] } } | Measure-Object -Maximum
    $Version = "$base.$([int]$last.Maximum + 1)"
}
if ($Version -notmatch "^$([regex]::Escape($base))\.\d+$") { throw "版本号要写成 $base.数字，例如 $base.1" }
if ($NotesFile) { $Notes = [IO.File]::ReadAllText((Resolve-Path $NotesFile)) }
if ($Publish -and -not $Notes.Trim()) { throw '发布需要更新说明：-Notes "……"' }
Write-Output "Aeri $Version  ($($head.Substring(0, 7)))"

# 软件从 YTM_VERSION 知道自己的版本；没有它的编译不会自动更新。
$env:YTM_VERSION = $Version
$env:CARGO_PROFILE_RELEASE_LTO = 'thin'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
Invoke-Checked '编译' { cargo build --release --locked }

$out = "$root\target\release-files\$Version"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force "$out\portable" | Out-Null
Copy-Item target\release\ytm-rs.exe, installer\portable.txt, README.md, LICENSE "$out\portable"
# 文件名是更新程序要找的名字（src/update.rs，asset_name）。
$setup = "$out\aeri-setup-$Version.exe"
$iscc = 'D:\Development\InnoSetup\ISCC.exe'
if (-not (Test-Path $iscc)) { throw "没找到 Inno Setup：$iscc" }
Invoke-Checked '制作安装程序' { & $iscc /Q "/DAppVersion=$Version" "/O$out" installer\ytm-rs.iss }
$zip = "$out\aeri-portable-$Version.zip"
Invoke-Checked '打包' { & "$env:SystemRoot\System32\tar.exe" -a -c -f $zip -C "$out\portable" ytm-rs.exe portable.txt README.md LICENSE }
$files = @($setup, $zip)
$sums = @{}
foreach ($f in $files) {
    $sums[(Split-Path $f -Leaf)] = 'sha256:' + (Get-FileHash $f -Algorithm SHA256).Hash.ToLower()
    Write-Output "$f  $([math]::Round((Get-Item $f).Length / 1MB, 1)) MB"
}
if (-not $Publish) { Write-Output '没有加 -Publish：只打了包，什么都没上传。'; return }

# 用 gh 已登录的账号，不弹登录窗口。
Invoke-Checked '推送代码' { & $git -c 'credential.helper=' -c 'credential.helper=!gh auth git-credential' push origin "${branch}:${branch}" }
$notesPath = "$out\notes.md"
[IO.File]::WriteAllText($notesPath, $Notes, (New-Object Text.UTF8Encoding $false))
# 先建草稿、传完文件再公开，软件不会读到缺文件的版本。
Invoke-Checked '创建发布' { gh release create "v$Version" $files --repo $repo --target $head --title "Aeri $Version" --notes-file $notesPath --draft }
$assets = (gh release view "v$Version" --repo $repo --json assets | ConvertFrom-Json).assets
foreach ($name in $sums.Keys) {
    $digest = ($assets | Where-Object name -eq $name).digest
    if ($digest -ne $sums[$name]) { throw "GitHub 上 $name 的校验值对不上（$digest），草稿没有公开" }
}
Invoke-Checked '公开发布' { gh release edit "v$Version" --repo $repo --draft=false --latest }
Write-Output "已发布：https://github.com/$repo/releases/tag/v$Version"

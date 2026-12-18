#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$platform = 'x86_64-pc-windows-msvc'

if ((rustc -vV) -notcontains "host: $platform") {
    throw '请在 Windows x64 上使用 MSVC 工具链打包。'
}

$root = Split-Path -Parent $PSScriptRoot
$target = [IO.Directory]::CreateDirectory((Join-Path $root 'target')).FullName
$stage = Join-Path $target "package-$([guid]::NewGuid())"
$zip = Join-Path $target 'pvz-guro-windows-x64.zip'

# 只构建当前提交，避免将工作区里尚未提交的代码和素材打进发行包。
New-Item -ItemType Directory -Path $stage | Out-Null

try {
    git -C $root -c core.autocrlf=false archive --format=zip -o "$stage/source.zip" HEAD
    Expand-Archive -LiteralPath "$stage/source.zip" -DestinationPath $stage
    # 隔离编译产物，避免复用其他提交的程序。静态链接 Visual C++ 运行库。
    $build = @(
        '--locked', '--release', '--target', $platform, '--target-dir', "$stage/target"
        '--manifest-path', "$stage/Cargo.toml"
        '--config', "target.$platform.rustflags=['-C', 'target-feature=+crt-static']"
    )
    cargo test @build
    cargo build @build --bin pvz-guro

    $files = @("$stage/target/$platform/release/pvz-guro.exe", "$stage/assets", "$stage/LICENSE", "$stage/README.md")
    Compress-Archive -LiteralPath $files -DestinationPath $zip -Force
    Write-Output $zip
} finally {
    if ((Resolve-Path -LiteralPath $stage).Path -eq $stage -and (Split-Path -Parent $stage) -eq $target) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}

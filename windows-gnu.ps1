# Dot-source in a PowerShell session with Rust's stable x86_64-pc-windows-gnu host.
param(
    [Parameter(Mandatory=$true)][string]$LlvmBin,
    [Parameter(Mandatory=$true)][string]$GnuBin
)
$compiler = Join-Path $LlvmBin 'x86_64-w64-mingw32-clang.exe'
$archive = Join-Path $LlvmBin 'llvm-ar.exe'
$rustTools = Join-Path $HOME '.cargo\bin'
$sysroot = & "$rustTools\rustc.exe" --print sysroot
$native = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'
$linker = Join-Path $native 'x86_64-w64-mingw32-gcc.exe'
foreach ($tool in $compiler,$archive,$linker,(Join-Path $native 'dlltool.exe'),(Join-Path $GnuBin 'as.exe')) {
    if (!(Test-Path -LiteralPath $tool)) { throw "Missing executable $tool" }
}
$assembler = & (Join-Path $GnuBin 'as.exe') --version
if (!($assembler -match 'x86_64-w64-mingw32')) {
    throw 'Provide a 64-bit MinGW GNU assembler'
}
$env:CC = $compiler
$env:AR = $archive
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $linker
$env:Path = "$native;$GnuBin;$LlvmBin;$rustTools;$env:Path"

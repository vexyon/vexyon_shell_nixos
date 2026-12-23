# Los programas que corren DENTRO de las máquinas virtuales (rust/guest):
# vexyon-guest.exe para Windows y vexyon-guest, estático, para cualquier Linux.
#
#     nix build .#guest-tools     ->  result/{vexyon-guest,vexyon-guest.exe}
#
# Van ya hechos en share/vexyon/guest de los dos repos: ni nixpkgs ni Arch
# tienen la biblioteca estándar de Rust para Windows, y así nadie se baja dos
# compiladores al instalar la shell. Esto es cómo se hacen: el compilador
# oficial de Rust y el enlazador de un nixpkgs FIJADO, así que salen los mismos
# bytes en cualquier equipo. Al cambiar rust/guest o rust/link: construir y
# copiar el resultado a los dos repos.
{ system ? "x86_64-linux" }:

let
  pkgs = import (fetchTarball {
    url = "https://github.com/NixOS/nixpkgs/archive/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6.tar.gz";
    sha256 = "sha256-NxW4dvb9hbBje56jymYsBWiG0ychvcbDJknuLDnO7zE=";
  }) { inherit system; };
  inherit (pkgs) lib;

  version = "1.99.1";
  dist = name: sha256: pkgs.fetchurl {
    url = "https://static.rust-lang.org/dist/${name}.tar.xz";
    inherit sha256;
  };
  rust = pkgs.stdenv.mkDerivation {
    pname = "rust-guest-toolchain";
    inherit version;
    srcs = [
      (dist "rustc-${version}-x86_64-unknown-linux-gnu" "2ff05ff9c08a90861e7f6e4065b40a8b87463b4576186fd613871c3e37f2091f")
      (dist "rust-std-${version}-x86_64-unknown-linux-gnu" "109b074225bf5b9ea3820890876bfdf4ed161adbfaf94b2b4b5984c85ee5d958")
      (dist "rust-std-${version}-x86_64-pc-windows-gnu" "b17e3bc962ff24b3bc47a750d838defed85b280746250e3a3ad029e6c1a29dd7")
      (dist "rust-std-${version}-x86_64-unknown-linux-musl" "1dd241eaeb19ff3b5180461c77bdee93d6cafc669eda9de834e7c06b0ec3ca95")
    ];
    sourceRoot = ".";
    nativeBuildInputs = [ pkgs.autoPatchelfHook ];
    buildInputs = [ pkgs.zlib pkgs.stdenv.cc.cc.lib ];
    dontStrip = true;
    installPhase = ''
      mkdir -p $out
      for d in rustc-*/rustc rust-std-*/rust-std-*; do cp -r $d/. $out/; done
      rm -f $out/manifest.in
    '';
  };
  mingw = pkgs.pkgsCross.mingwW64;
  src = lib.fileset.toSource {
    root = ../rust;
    fileset = lib.fileset.unions [ ../rust/guest ../rust/link ];
  };
in
pkgs.stdenv.mkDerivation {
  pname = "vexyon-guest";
  version = "3.0.0";
  inherit src;
  cargoRoot = "guest";
  cargoDeps = pkgs.rustPlatform.importCargoLock { lockFile = ../rust/guest/Cargo.lock; };
  nativeBuildInputs = [ pkgs.cargo pkgs.rustPlatform.cargoSetupHook mingw.stdenv.cc ];
  env = {
    RUSTC = "${rust}/bin/rustc";
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "x86_64-w64-mingw32-gcc";
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = "-L native=${mingw.windows.pthreads}/lib -C link-arg=-Wl,--no-insert-timestamp";
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS = "-C linker=rust-lld -C link-self-contained=yes";
  };
  buildPhase = ''
    cd guest
    for t in x86_64-pc-windows-gnu x86_64-unknown-linux-musl; do
      cargo build --release --offline --locked --target $t
    done
  '';
  installPhase = ''
    install -Dm755 target/x86_64-pc-windows-gnu/release/vexyon-guest.exe -t $out
    install -Dm755 target/x86_64-unknown-linux-musl/release/vexyon-guest -t $out
  '';
  dontStrip = true;
  dontPatchELF = true;
}

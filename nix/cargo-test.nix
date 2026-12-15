{
  lib,
  stdenv,
  rustPlatform,
  openssl,
}:
rustPlatform.buildRustPackage {
  pname = "kakaotalk-database";
  inherit ((lib.importTOML ../Cargo.toml).package) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  # cargoSetupHook would export LIBSQLITE3_SYS_USE_PKG_CONFIG=1 and link nixpkgs sqlcipher instead of the bundled one.
  dontCargoUseSystemLibs = true;

  buildInputs = lib.optionals stdenv.hostPlatform.isLinux [ openssl ];
}

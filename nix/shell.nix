{ pkgs }:
{
  default = pkgs.mkShell {
    packages = with pkgs; [
      cargo
      clippy
      rust-analyzer
      rustc
      rustfmt
    ];
    buildInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.openssl ];
    RUST_SRC_PATH = pkgs.rustPlatform.rustLibSrc;
  };
}

{
  description = "Hausautomatisierung auf Basis von EtherCAT-Klemmen";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  # Bewusst ohne flake-utils: ein Input weniger, und die Systemliste ist hier
  # ohnehin kurz.
  outputs = { self, nixpkgs }:
    let
      systeme = [ "x86_64-linux" "aarch64-linux" ];
      fuerAlle = f: nixpkgs.lib.genAttrs systeme (system: f nixpkgs.legacyPackages.${system});
    in
    {
      devShells = fuerAlle (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = [
            pkgs.rustc
            pkgs.cargo
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
            pkgs.pkg-config
          ];

          buildInputs = [
            # Auf Linux braucht ethercrab weder libpcap noch libudev: es
            # oeffnet den Raw-Socket ueber nix/libc selbst, pcap ist dort nur
            # der Windows-Pfad. Beide bleiben vorerst stehen, bis der erste
            # Lauf an echter Hardware zeigt, ob wirklich nichts danach greift.
            pkgs.libpcap
            pkgs.udev
          ];

          # Damit rust-analyzer die Standardbibliothek findet.
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

          shellHook = ''
            echo "Hausautomatisierung — Entwicklungsumgebung"
            echo "  cargo build         bauen"
            echo "  cargo test          testen"
            echo "  cargo run -p ha-dienst -- --mock    im Mock-Modus starten"
          '';
        };
      });

      formatter = fuerAlle (pkgs: pkgs.nixpkgs-fmt);
    };
}

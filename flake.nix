{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    naersk = {
      url = "github:nix-community/naersk";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    flakelight-treefmt = {
      url = "github:m15a/flakelight-treefmt";
      inputs.flakelight.inputs.nixpkgs.follows = "nixpkgs";
    };
  };
  outputs =
    {
      self,
      flakelight-treefmt,
      naersk,
      ...
    }:
    flakelight-treefmt ./. {
      inputs.self = self;

      package =
        pkgs:
        let
          naersk' = pkgs.callPackage naersk { };
        in
        naersk'.buildPackage {
          src = ./.;
          nativeBuildInputs = [ pkgs.cmake ];
        };

      devShell = pkgs: {
        packages = with pkgs; [
          cargo
          clippy
          cmake
          nil
          rust-analyzer
          rustc
        ];
      };

      treefmtConfig.programs = {
        nixfmt = {
          enable = true;
          strict = true;
        };
        rustfmt.enable = true;
      };
    };
}

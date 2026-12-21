{
  description = "Development tools for the Rulon web panel";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      inherit (pkgs) nodejs_24 playwright-driver;

      # The playwright-test package would add 2 GB of other browsers.
      playwright = pkgs.writeShellScriptBin "playwright" ''
        exec ${nodejs_24}/bin/node ${playwright-driver}/cli.js "$@"
      '';
    in
    {
      # Without a C compiler, so that Cargo keeps using the one from the system.
      devShells.x86_64-linux.default = pkgs.mkShellNoCC {
        packages = [
          nodejs_24
          playwright
        ];

        PLAYWRIGHT_BROWSERS_PATH = playwright-driver.selectBrowsers {
          withChromium = false;
          withFfmpeg = false;
          withFirefox = false;
          withWebkit = false;
        };
        # Lets scripts load it with require("playwright-core").
        NODE_PATH = pkgs.linkFarm "playwright-node-path" { playwright-core = playwright-driver; };
      };
    };
}

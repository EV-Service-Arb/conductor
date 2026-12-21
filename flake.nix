{
  nixConfig = {
    extra-substituters = [ "https://valeratrades.cachix.org" ];
    extra-trusted-public-keys = [ "valeratrades.cachix.org-1:gXVwhzO5YB+BaiEJYT48qZgzdaErGQew6xtZcz4Fo1Q=" ];
  };

  inputs = {
    v_flakes.url = "github:EV-Main/v_flakes?ref=v1.6";
    # the driver and the headless Chromium a Maps pack read by gmaps_scan_pack's browser runs on
    browser_manipulation = {
      url = "github:valeratrades/browser_manipulation?ref=v0.4.6";
      inputs.v_flakes.follows = "v_flakes";
    };
  };

  outputs = { self, v_flakes, browser_manipulation }:
    let
      # docs/port_range.md; this repository's ten are its first
      SA_PORT_RANGE = { from = 52800; to = 52900; };
      inherit (v_flakes) flake-utils pre-commit-hooks;
      manifest = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package;
      # The binary (crates/server, `[[bin]] name`), the image and the release all go
      # by this name; the workspace root has no package of its own.
      pname = "panel";
    in
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import v_flakes.default_nixpkgs { inherit system; };
        lib = pkgs.lib;
        rust = v_flakes.rs.default_nightly system;
        # mold is Linux-only — the adapter throws at *eval* time on Darwin, which
        # would break every target on a mac, not just the ones that link.
        stdenv = if pkgs.stdenv.hostPlatform.isDarwin then pkgs.stdenv else pkgs.stdenvAdapters.useMoldLinker pkgs.stdenv;

        # Single source for the container's exposed port and the prod bind.
        port = 59120;

        local = n: toString (SA_PORT_RANGE.from + n);
        # what browser_manipulation drives, for MAPS_PACK=browser
        playwrightEnv = {
          PLAYWRIGHT_CLI_JS = "${browser_manipulation.packages.${system}.patchright}/package/cli.js";
          PLAYWRIGHT_NODE_EXE = "${pkgs.nodejs}/bin/node";
          PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD = "1";
        };
        headlessShell = browser_manipulation.packages.${system}.headless-shell;
        localEnv = {
          SA_PORT_RANGE = "${toString SA_PORT_RANGE.from}-${toString SA_PORT_RANGE.to}";
          PANEL_BIND = "127.0.0.1:${local 0}";
          PANEL_WEB_PORT = local 1; # the front end's `npm run dev`
          FIGMA_STACK_PORT = local 9; # `nix run .#figma`'s (`dev --port --fixed`), the next one its own too
          E2E_STACK_PORT = local 7; # `nix run .#e2e`'s (`dev --port`), its next dev on the next
          E2E_FIXED_STACK_PORT = local 11; # `nix run .#e2e -- -c tests/e2e/fixed.config.ts`'s (`dev --port --fixed`), the next one its own too
          CUSTODY_BIND = "127.0.0.1:${local 2}"; # custody's, a local key in place of KMS's
          BROWSERS_BIND = "127.0.0.1:${local 5}"; # sa_browsers' runner
          PROD_SSH = prodSsh;
          PROD_RESTORE = lib.getExe prodRestore;
          QUERIES_CACHE_SYNC = lib.getExe queriesCacheSync;
        };

        # prod's host, as ~/.ssh/config names it
        prodSsh = "rpi5-ts";
        # prod's SQLite files from their litestream replicas; local-stack's --from-prod, and whoever needs a copy
        prodRestore = pkgs.writeShellApplication {
          name = "prod-restore";
          runtimeInputs = with pkgs; [ coreutils git litestream sops yq-go ];
          text = builtins.readFile ./scripts/prod-restore.sh;
        };
        # a state's queries cache and prod's, each given what the other lacks; PANEL_BIN the caller's, so local-stack builds no conductor of Nix's for it
        queriesCacheSync = pkgs.writeShellApplication {
          name = "queries-cache-sync";
          runtimeInputs = with pkgs; [ coreutils openssh ];
          text = "export PROD_SSH=${prodSsh}\n" + builtins.readFile ./scripts/queries-cache-sync.sh;
        };

        # `nix run .#gen`: the conductor's OpenAPI document (crates/gen) and the front end's client
        # types generated from it, committed.
        gen = pkgs.writeShellApplication {
          name = "gen";
          runtimeInputs = [ rust pkgs.git pkgs.nodejs ];
          text = ''
            cd "$(git rev-parse --show-toplevel)"
            # resolved on a copy: under a [patch.crates-io] path override cargo would rewrite the committed
            # lock into the path form the Nix build cannot vendor, from inside the pre-commit hook
            lock="$(mktemp -d)"
            trap 'rm -r "$lock"' EXIT
            cp Cargo.lock "$lock/"
            cargo --config "resolver.lockfile-path=\"$lock/Cargo.lock\"" run -q -p sa_gen -- "$@"
            cd frontend && npm run -s gen:api
          '';
        };

        pre-commit-check = pre-commit-hooks.lib.${system}.run (
          let base = v_flakes.files.preCommit { inherit pkgs; stripClaudeSignature = true; }; in
          base // {
            hooks = base.hooks // {
              # Regenerate and re-stage rather than assert: a stale mirror type-checks against
              # itself and fails at runtime, in the browser.
              generated = {
                enable = true;
                name = "regenerate derived files";
                entry = "bash -c '${gen}/bin/gen && git add -A frontend/src/shared/api/openapi.json frontend/src/shared/api/schema.ts frontend/src/shared/api/validators.ts frontend/src/shared/api/services/*.validators.ts'";
                pass_filenames = false;
                require_serial = true;
                files = "^(crates/.*\\.(rs|toml)|Cargo\\.(toml|lock)|contracts/.*)$"; # what the document is built from: a front-end-only commit skips the build
              };
              # `test = false` keeps a crate's harnesses from building; a test written there would never run
              untested = {
                enable = true;
                name = "no tests in a crate built with test = false";
                entry = toString (pkgs.writeShellScript "untested" ''
                  for m in crates/*/Cargo.toml; do
                    grep -q '^test = false' "$m" || continue
                    if grep -rnE '#\[(tokio::)?test' "$(dirname "$m")/src"; then echo "$m: test = false, so the above never run" >&2; exit 1; fi
                  done
                '');
                pass_filenames = false;
                files = "^crates/.*\\.(rs|toml)$";
              };
              # A conductor release ships against its peers' vendored documents: each must already be released.
              peers-released = {
                enable = true;
                name = "peers' vendored documents are released";
                entry = "bash -c 'case \"$PRE_COMMIT_REMOTE_BRANCH\" in refs/tags/v*) ${gen}/bin/gen --released;; esac'";
                pass_filenames = false;
                always_run = true;
                stages = [ "pre-push" ];
              };
              # English from the code, stale and orphaned translations dropped, the untranslated asked of ask_llm:
              # nothing in messages/ is edited but ru overrides.
              i18n = {
                enable = true;
                name = "regenerate i18n catalogues";
                entry = toString (pkgs.writeShellScript "i18n" ''
                  npm --prefix frontend run --silent i18n || exit 1
                  if (exec 3<>/dev/tcp/127.0.0.1/11434) 2>/dev/null; then # `ask_llm -m translate` is ollama's translategemma
                    npm --prefix frontend run --silent i18n:translate || exit 1
                  else
                    echo "i18n: ollama is not listening on :11434, so the untranslated keys stay untranslated (served as English); \`ollama serve\` and rerun \`npm --prefix frontend run i18n:translate\` before a release" >&2
                  fi
                  git add -A frontend/messages
                '');
                pass_filenames = false;
                require_serial = true;
                files = "^frontend/(src|messages)/"; # the code the catalogues are read from, and the catalogues
              };
            };
          }
        );
        rs = v_flakes.rs {
          inherit pkgs rust;
          pinDeps = true;
          build.workspace = {
            "./crates/server" = [ "git_version" "log_directives" "api_docs" ];
          };
        };
        js = v_flakes.js { inherit pkgs; packages = [ "frontend" ]; };
        oldestSupportedVersion = "nightly-2026-06-29";
        github = v_flakes.github {
          inherit pkgs pname rs js;
          enable = true;
          inherit oldestSupportedVersion;
          containerRelease = { };
          figma = { on = "publish"; }; # the render needs .local's data, the peers and a browser key, which only a developer's machine has
          jobs.default = true;
          jobs.errors.install.packages = [ "ffmpeg" ]; # crates/browsers/tests/runner.rs cuts its films with ffmpeg
          jobs.errors.exclude = [ "frontend-typecheck" ];
          jobs.errors.augment = [ (e2e // { ciCache = [ e2e.ciCache rs.ciCache ]; }) frontendTypecheck ]; # e2e: local-stack's conductor build
          jobs.warnings.exclude = [ "code-duplication" ];
          jobs.warnings.augment = [{ name = "code-duplication"; args.excludePatterns = [ "frontend/src/shared/api/schema.ts" "frontend/src/shared/api/services/**" "frontend/src/shared/api/views.ts" "crates/server/src/connections.rs" ]; }]; # generated; connections.rs: its route table, alike by nature to kit.rs'
          lfs = false;
          envrc.extra = "watch_file scripts/local-stack.sh"; # baked into the shell's `figma`
        };
        readme = v_flakes.readme-fw {
          inherit pkgs;
          pname = "conductor"; # CI keys the badge gist by the repo name, not the binary's
          defaults = true;
          inherit oldestSupportedVersion;
          rootDir = ./.;
          badges = [ "msrv" "loc" "ci" ];
        };
        combined = v_flakes.utils.combine { inherit rust; modules = [ rs js github readme ]; };

        build_rust = v_flakes.rs.build_nightly system;
        rustPlatform = pkgs.makeRustPlatform { rustc = build_rust; cargo = build_rust; inherit stdenv; };
        # `.cargo` holds dev-only accelerators (sccache rustc-wrapper, cranelift,
        # mold) the hermetic sandbox lacks — drop it so the pure build uses nix's
        # own toolchain instead of failing on a missing `sccache` on PATH.
        pureSrc = lib.cleanSourceWith {
          src = lib.cleanSource ./.;
          filter = path: _type: baseNameOf path != ".cargo";
        };

        # placement's crates are a git dependency (crates/server, crates/placement_overlay)
        cargoLock = {
          lockFile = ./Cargo.lock;
          allowBuiltinFetchGit = true;
        };

        bin = rustPlatform.buildRustPackage {
          inherit pname cargoLock;
          version = manifest.version;
          src = pureSrc;
          cargoBuildFlags = [ "-p" "sa_server" ];
          nativeBuildInputs = with pkgs; [ pkg-config ];
          # ev_lib's `sentry` turns on reqwest's native-tls, which is OpenSSL on Linux
          # (Security.framework on Darwin, which needs nothing here).
          buildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.openssl ];
          # `cargo test` runs in the devShell and CI; the tests bind loopback servers (fake
          # Telegram, PostHog and concierge), which the Darwin sandbox refuses unless asked
          doCheck = false;
          auditable = false; # cargo-auditable doesn't support edition 2024
          meta.description = "the panel binary";
          PANEL_BUILD_REV = self.rev or self.dirtyRev; # what a replica's upstream answers it was built from (crates/server/src/replica.rs)
        };
        # The guard (crates/guard): a Cloud Run job, out of the cluster, every 15 minutes. Its image carries the accounts'
        # exports as of the commit it is built from; what it holds each to is the definition the conductor publishes beside it.
        guardProject = "gen-lang-client-0759123990"; # where the guard runs, and evinvest's export lives
        guardRegion = "europe-west1";
        guardRepoId = "1397824160"; # EV-Service-Arb/conductor's GitHub id, which a rename keeps: its release tags deploy the guard
        guardSa = "sa-guard@${guardProject}.iam.gserviceaccount.com"; # an account id is 6 to 30 characters
        guard = rustPlatform.buildRustPackage {
          pname = "guard";
          inherit cargoLock;
          version = manifest.version;
          src = pureSrc;
          cargoBuildFlags = [ "-p" "sa_guard" ];
          doCheck = false;
          auditable = false; # cargo-auditable doesn't support edition 2024
          meta.description = "the guard";
        };
        guardImage = pkgs.dockerTools.buildLayeredImage {
          name = "guard";
          config.Entrypoint = [ "${guard}/bin/guard" "tick" ];
          config.Env = [
            "GUARD_EXPORTS=${guardExports (import ./nix/google.nix)}"
            "GUARD_PROJECT=${guardProject}"
            "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
          ];
        };
        guardExports = google: builtins.toJSON (map (a: a.export.table) (builtins.filter (a: a.export != null) google.accounts));
        # The checkout's nix/google.nix, so an edit counts on save.
        googleNix = ''"$(git rev-parse --show-toplevel)/nix/google.nix"'';

        # Custody (crates/custody, docs/ARCHITECTURE.md Custody): a Cloud Run service in the guard's project, out of
        # the cluster. KMS's key people's model credentials are wrapped under never leaves Google; the conductor's pod
        # calls as itself (contract.deploy.identity), through the workload identity provider of the cluster's tokens.
        googleProjectNumber = "457304112528";
        custodySa = "sa-custody@${guardProject}.iam.gserviceaccount.com"; # what custody runs as: the key's one user
        custodyCaller = "sa-custody-caller@${guardProject}.iam.gserviceaccount.com"; # the conductor, federated: custody's one caller
        custodyDeployer = "sa-custody-deploy@${guardProject}.iam.gserviceaccount.com"; # a release tag's workflow
        custodyKey = "projects/${guardProject}/locations/${guardRegion}/keyRings/custody/cryptoKeys/credentials";
        custodyUrl = "https://custody-${googleProjectNumber}.${guardRegion}.run.app";
        custodyProvider = lib.removePrefix "https://iam.googleapis.com/" contract.deploy.identity.audience;
        custodySubject = "system:serviceaccount:service-arb:${contract.deploy.identity.serviceAccount}"; # the namespace devops renders the conductor into
        custody = rustPlatform.buildRustPackage {
          pname = "custody";
          inherit cargoLock;
          version = manifest.version;
          src = pureSrc;
          cargoBuildFlags = [ "-p" "sa_custody" ];
          doCheck = false;
          auditable = false; # cargo-auditable doesn't support edition 2024
          meta.description = "custody";
        };
        custodyDeploy = pkgs.writeShellApplication {
          name = "custody-deploy";
          runtimeInputs = [ pkgs.google-cloud-sdk pkgs.skopeo ];
          text = ''
            P=${guardProject} R=${guardRegion}
            image="$R-docker.pkg.dev/$P/custody/custody:$(basename ${custodyImage} | cut -c1-32)"
            skopeo copy --insecure-policy --dest-creds "oauth2accesstoken:$(gcloud auth print-access-token)" docker-archive:${custodyImage} "docker://$image"
            # one instance: its caps are in its memory
            gcloud run deploy custody --project "$P" --region "$R" --image "$image" --service-account ${custodySa} \
              --no-allow-unauthenticated --ingress all --min-instances 0 --max-instances 1 --cpu 1 --memory 256Mi --quiet
          '';
        };
        custodyImage = pkgs.dockerTools.buildLayeredImage {
          name = "custody";
          config.Entrypoint = [ "${custody}/bin/custody" ];
          config.Env = [
            "APP_ENV=production"
            "CUSTODY_KMS_KEY=${custodyKey}"
            "CUSTODY_CALLER=${custodyCaller}"
            "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
          ];
        };

        # The CLI must be the lock's `wasm-bindgen`: a skew is a hard error at bindgen time.
        wasmBindgen = (lib.findFirst (p: p.name == "wasm-bindgen") (throw "Cargo.lock holds no wasm-bindgen") (lib.importTOML ./Cargo.lock).package).version;
        wasm-bindgen-cli =
          let cli = pkgs."wasm-bindgen-cli_${lib.replaceStrings [ "." ] [ "_" ] wasmBindgen}" or (throw "nixpkgs has no wasm-bindgen-cli ${wasmBindgen}, the lock's wasm-bindgen"); in
          assert lib.assertMsg (cli.version == wasmBindgen) "wasm-bindgen-cli ${cli.version} is not the lock's wasm-bindgen ${wasmBindgen}";
          cli;
        # crates/placement_overlay as the front end imports it: wasm-bindgen's module, its .d.ts, the wasm
        placementOverlay = rustPlatform.buildRustPackage {
          pname = "placement_overlay";
          version = manifest.version;
          inherit cargoLock;
          src = pureSrc;
          nativeBuildInputs = [ wasm-bindgen-cli pkgs.binaryen ];
          buildPhase = ''
            runHook preBuild
            cargo build --release -p placement_overlay --target wasm32-unknown-unknown
            wasm-bindgen --target web --out-dir "$out" --out-name placement_overlay target/wasm32-unknown-unknown/release/placement_overlay.wasm
            wasm-opt -Oz "$out/placement_overlay_bg.wasm" -o "$out/placement_overlay_bg.wasm"
            runHook postBuild
          '';
          installPhase = "true";
          doCheck = false;
          auditable = false; # cargo-auditable doesn't support edition 2024
          meta.description = "the home map's placement overlay";
        };
        # The same into the checkout, unoptimised: next dev imports it (local-stack --dev).
        placementOverlayDev = pkgs.writeShellApplication {
          name = "placement-overlay";
          runtimeInputs = [ wasm-bindgen-cli pkgs.gitMinimal pkgs.jq ]; # the shell's cargo
          text = ''
            cd "$(git rev-parse --show-toplevel)"
            cargo build -q -p placement_overlay --target wasm32-unknown-unknown
            target="$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)"
            wasm-bindgen --target web --out-dir frontend/src/shared/placement_overlay --out-name placement_overlay "$target/wasm32-unknown-unknown/debug/placement_overlay.wasm"
          '';
        };

        # The front end's typecheck, its overlay's module built first where the checkout has none (gitignored)
        frontendTypecheck =
          let p = js.script "frontend" "typecheck"; in
          p // {
            prepare = pkgs.writeShellApplication {
              name = "frontend-typecheck-install";
              runtimeInputs = [ rust pkgs.stdenv.cc pkgs.mold pkgs.gitMinimal ]; # placementOverlayDev's cargo
              text = ''
                ${lib.getExe p.prepare}
                cd "$(git rev-parse --show-toplevel)"
                [ -d frontend/src/shared/placement_overlay ] || ${lib.getExe placementOverlayDev}
              '';
            };
            ciCache = [ p.ciCache rs.ciCache ];
          };

        # The front end's static export (`next build` → out/), served by `panel serve` from
        # PANEL_WEB_DIR on the same origin as /api and /auth.
        frontend = pkgs.buildNpmPackage {
          pname = "${pname}-frontend";
          version = manifest.version;
          src = lib.cleanSourceWith {
            src = lib.cleanSource ./frontend;
            filter = path: _type: !(builtins.elem (baseNameOf path) [ "node_modules" ".next" "out" ]);
          };
          npmDepsHash = "sha256-3UW1bVqest8SOUNa9XPSmGMguKRcpe4ggIdVv36ak8s=";
          env = {
            NEXT_TELEMETRY_DISABLED = "1";
          };
          # Turbopack talks to its node workers over a loopback socket, which the Darwin
          # sandbox refuses unless asked.
          __darwinAllowLocalNetworking = true;
          # Turbopack's build stalls in the sandbox after "Compiled successfully" (its
          # PostCSS worker never hands back); webpack makes the same export.
          npmBuildFlags = [ "--" "--webpack" ];
          # next writes its cache under HOME, which the sandbox does not have
          # the image is the release: every key translated, as committed
          preBuild = ''
            export HOME="$TMPDIR"
            cp -r --no-preserve=mode ${placementOverlay} src/shared/placement_overlay
            npm run i18n:release
          '';
          installPhase = ''
            runHook preInstall
            cp -r out "$out"
            runHook postInstall
          '';
          meta.description = "the front end's static export";
        };

        # Grafana (docs/ARCHITECTURE.md, Grafana): the tilers plugin lays out the services' boards
        tilersPlugin = pkgs.fetchzip {
          url = "https://github.com/EV-Main/tilers/releases/download/grafana-v0.6.0/evmain-tilers-app-0.6.0.zip";
          hash = "sha256-NDxPRBj29ZmAb5ROp9SxPCSvrG0C+CVDWYPljcBeW4k=";
        };

        # Infinity's package for this platform alone: the catalog's default zip carries every platform's backend
        infinityPlugin = pkgs.grafanaPlugins.grafanaPlugin {
          pname = "yesoreyeram-infinity-datasource";
          version = "4.1.0";
          zipHash = {
            x86_64-linux = "sha256-pzgHZ2abzFzyKvBIQOTzlirus+AUTE0/VfP2zYnL06I=";
            aarch64-linux = "sha256-1fZ7v7mkleROOessTSbLB6wQH2HLMbhJdVGiqaaC/pg=";
          };
        };

        # Grafana without what no browser here loads: its source maps and API explorer
        grafanaPruned = pkgs.runCommand "grafana-pruned" { } ''
          cp -r --no-preserve=mode ${pkgs.grafana} $out
          chmod +x $out/bin/grafana
          find $out/share/grafana/public -name '*.map' -delete
          rm -r $out/share/grafana/public/build-swagger
        '';

        # PANEL_GRAFANA_SERVER: `serve` gives it its socket, data dir, provisioning, root URL and sign-in
        # settings; the rest is fixed here, cut to what the dashboards use (docs/ARCHITECTURE.md, Deploy
        # requirements). Warnings and up on serve's stderr.
        grafanaServer = pkgs.writeShellScript "grafana-server" ''
          export GF_PATHS_LOGS="$GF_PATHS_DATA/log"
          export GF_PATHS_PLUGINS="${pkgs.linkFarm "grafana-plugins" [
            { name = "yesoreyeram-infinity-datasource"; path = infinityPlugin; }
            { name = "marcusolsson-dynamictext-panel"; path = pkgs.grafanaPlugins.marcusolsson-dynamictext-panel; }
            { name = "evmain-tilers-app"; path = tilersPlugin; }
          ]}"
          export GF_PLUGINS_ALLOW_LOADING_UNSIGNED_PLUGINS=evmain-tilers-app
          export GF_SECURITY_ALLOW_EMBEDDING=true
          export GF_PLUGINS_PREINSTALL_DISABLED=true # its plugin dir is the store's
          export GF_LIVE_MAX_CONNECTIONS=0
          export GF_ANALYTICS_REPORTING_ENABLED=false GF_ANALYTICS_CHECK_FOR_UPDATES=false GF_ANALYTICS_CHECK_FOR_PLUGIN_UPDATES=false
          export GF_UNIFIED_ALERTING_ENABLED=false GF_NEWS_NEWS_FEED_ENABLED=false GF_PUBLIC_DASHBOARDS_ENABLED=false GF_SNAPSHOTS_ENABLED=false
          export GF_QUERY_HISTORY_ENABLED=false GF_EXPLORE_ENABLED=false GF_CLOUD_MIGRATION_ENABLED=false GF_RECORDED_QUERIES_ENABLED=false
          export GF_PROFILE_ENABLED=false GF_HELP_ENABLED=false
          # its own, not the pod's; Infinity inherits both.
          # The heap is kept by GOGC: a limit near the live heap (~70 MiB idle, ~105 after a while of loads) spins the GC
          export GOGC=50 GOMEMLIMIT=200MiB
          export GF_LOG_MODE=console GF_LOG_LEVEL=warn
          exec ${grafanaPruned}/bin/grafana server --homepath ${grafanaPruned}/share/grafana
        '';

        # The database: one SQLite file on the pod's volume, created and migrated by `serve` on
        # start (no init container, no migrate step), replicated off the pod by the cluster's
        # litestream — which is what `sqlite` below asks for. One writer: one pod, replaced
        # (Recreate), never two at once on the volume.
        dbPath = "/data/panel.db";
        # the queries cache's every version of an answer but the latest: its own file, replicated beside it
        historyDbPath = "/data/queries_history.db";
        # the config file, in the image the deploy's literal `sa_conductor.json` mounted (docs/ARCHITECTURE.md, Deploy requirements)
        configPath = "/etc/settings/sa_conductor.json";

        # sa_browsers' browser: Chrome 151 is what the measured devices' UA says (crates/browsers)
        orbita = import ./nix/orbita.nix { inherit pkgs; } "151";
        multilogin = import ./nix/multilogin.nix { inherit pkgs; };

        contract = import ./nix/contract.nix;
        inherit (contract) provides consumes;
        deploy = contract.deploy // {
          # The Google accounts (docs/ARCHITECTURE.md, Google accounts): a literal mounted here, each
          # account's secrets named in it as `{ env = "…"; }`, from the sops-backed Secret.
          configFile = configPath;
        };
        containerStd = v_flakes.container.implement {
          inherit pkgs;
          containers."" = {
            inherit port;
            inherit (contract) secretEnv;
            mounts = [ "/data" ];
            sqlite = [ dbPath historyDbPath ];
            # Grafana's own sqlite: its state is provisioned again on every start
            unreplicated = [ "/data/grafana" ];
            healthPath = "/health";
            # a source that gets a 5xx retries from its outbox; nothing is lost while down
            criticality = "normal";
            entrypoint = [ "${bin}/bin/${pname}" "--config" configPath "--spend-real-quota-i-am-certain" "serve" "--bind" "0.0.0.0:${toString port}" ];
            # /bin/panel, for `kubectl exec … panel migrate` and the like; /bin/chrome-headless-shell, MAPS_PACK_CHROMIUM's
            contents = [ bin headlessShell ];
            # the production guards (`#[required_in("production")]`) are armed wherever it runs
            env = {
              APP_ENV = "production";
              PANEL_DB_PATH = dbPath;
              PANEL_HISTORY_DB_PATH = historyDbPath;
              PANEL_GRAFANA_DIR = "/data/grafana";
              # alerts by mail: the mailbox concierge mails from; devops maps its app password to SMTP_PASSWORD
              PANEL_CUSTODY_URL = custodyUrl;
              PANEL_CUSTODY_TOKEN_FILE = contract.deploy.identity.path;
              PANEL_CUSTODY_PROVIDER = custodyProvider;
              PANEL_CUSTODY_CALLER = custodyCaller;
              SMTP_HOST = "smtp.gmail.com";
              SMTP_USERNAME = "admin@evinvest.ltd";
              MAIL_FROM = "Service-Arb <admin@evinvest.ltd>"; # Gmail refuses a From that is not the mailbox
            };
            # the epoch versions the sa catalog `serve` publishes to concierge: it must travel with
            # the build, or a tag whose catalog changed boots on the previous epoch and is refused
            imageEnv = [ "PANEL_WEB_DIR=${frontend}" "PANEL_GRAFANA_SERVER=${grafanaServer}" "PANEL_BUILD_EPOCH=${toString self.lastModified}" ] ++ lib.mapAttrsToList (k: v: "${k}=${v}") playwrightEnv;
          };
        };
        # `implement` knows no key for these, and throws on one it does not know.
        extra = {
          "" = deploy // { inherit provides consumes; };
        };
        containers = lib.mapAttrs (name: c: c // { contract = c.contract // extra.${name}; }) containerStd.containers;

        # The front end's own screens into Figma (frontend/tests/e2e), by `@evinvest/figma-render`'s bin;
        # the loop is the `figma-render` skill.
        figmaFile = "8Z2zYr2Mwq4qmnjgp19kuS"; # "panel — renders", in the Pro team "EV Invest"
        # a stack outliving its run (tests/e2e/stack.ts), by its state dir: `--stop` stops it, `--restart` starts the run on a new one
        stackRun = { state }: run: ''
          stop() {
            local pid
            pid="$(cat "${state}/pid" 2>/dev/null)" || return 0
            ps -o args= -p "$pid" | grep -q local-stack || return 0
            kill -TERM "$pid"
            for _ in $(seq 60); do kill -0 "$pid" 2>/dev/null || return 0; sleep 0.5; done
            echo "local-stack $pid did not stop in 30s" >&2
            exit 1
          }
          case "''${1:-}" in
          --stop) stop; exit 0 ;;
          --restart) stop; shift ;;
          esac
          ${run}
        '';
        figma = (js.playwright {
          name = "figma";
          package = "frontend";
          config = "tests/e2e";
          env = localEnv;
          runtimeInputs = [ dev pkgs.procps pkgs.gnugrep ];
          run = stackRun { state = "../result/port-$FIGMA_STACK_PORT"; } ''exec node_modules/.bin/evinvest-figma-render -c tests/e2e/figma.config.ts --file ${figmaFile} "$@"'';
        }).program;
        # The front end's behaviour over the same stack: every spec in frontend/tests/e2e but the renders.
        e2e = js.playwright {
          name = "e2e";
          package = "frontend";
          config = "tests/e2e";
          env = localEnv;
          runtimeInputs = [ dev pkgs.procps pkgs.gnugrep ];
          run = stackRun { state = "../result/port-$E2E_STACK_PORT"; } ''exec playwright test -c tests/e2e "$@"'';
        };
        # In the devShell, not an app: built in another environment, every crate's fingerprint is stale.
        testTimeline = pkgs.writeShellApplication {
          name = "test-timeline";
          runtimeInputs = with pkgs; [ coreutils gawk gnugrep gnused git jq cargo-nextest ];
          text = builtins.readFile ./scripts/test.sh;
        };

        # The conductor (dev sign-in), sites_panel and the landings beside its checkout, wired
        # together on this machine; the script is the source, shellchecked here (docs/LOCAL.md). It builds the
        # binary and the front end itself, unless PANEL_BIN / PANEL_WEB_DIR name others: the
        # app does not depend on them, so naming a cargo build skips the Nix one.
        localStack = pkgs.writeShellApplication {
          name = "local-stack";
          runtimeInputs = with pkgs; [ coreutils curl gawk jq git gnused iproute2 procps util-linux nodejs_22 watchexec sops openssh gnutar sqlite ];
          text = lib.concatStrings (lib.mapAttrsToList (k: v: "export ${k}=${v}\n") localEnv) + builtins.readFile ./scripts/local-stack.sh;
        };

        # `nix run .#dev`'s peers, from the checkouts _.siblings-local.json names; a user's entry may name a `command` (docs/LOCAL.md)
        devPeers = [ "sites_panel" "review_archive" ];
        devUsers = { };
        devPrelude = lib.concatStrings (lib.mapAttrsToList
          (user: peers:
            "if [ \"$(id -un)\" = ${lib.escapeShellArg user} ]; then\n"
            + lib.concatStrings (lib.mapAttrsToList
              (peer: o:
                assert lib.assertMsg (builtins.elem peer devPeers) "devUsers.${user}.${peer}: not one of devPeers";
                assert lib.assertMsg (lib.subtractLists [ "command" ] (lib.attrNames o) == [ ]) "devUsers.${user}.${peer}: only command";
                lib.concatStrings (lib.mapAttrsToList (k: v: "export DEV_${lib.toUpper k}_${peer}=${lib.escapeShellArg v}\n") o))
              peers)
            + "fi\n")
          devUsers);
        # what local-stack builds and runs with, in either dev shell
        stackPackages = with pkgs; [
          mold
          pkg-config
          openssl # sentry's native-tls
          placementOverlayDev
        ];
        dev = pkgs.writeShellApplication {
          name = "dev";
          runtimeInputs = [ pkgs.coreutils ];
          text = devPrelude + ''exec ${lib.getExe localStack} --dev "$@"'';
        };
      in
      {
        apps = {
          help = v_flakes.utils.help {
            inherit pkgs self system;
            about = "  cargo test                      every test; the database ones on throwaway SQLite files\n"
              + "  panel --help                    the CLI itself";
          };
          publish = github.publish;
          gen = { type = "app"; program = lib.getExe gen; meta.description = "the OpenAPI document and the front end's client types from it (pre-commit runs it too)"; };
          dev = { type = "app"; program = lib.getExe dev; meta.description = "the conductor and its peers under watch: a conductor already serving is replaced, a peer used (docs/LOCAL.md)"; };
          e2e = { type = "app"; program = lib.getExe e2e.program; meta.description = "the front end's behaviour over a stack of its own (frontend/tests/e2e, the renders aside); args go to `playwright test`"; };
          figma = { type = "app"; program = lib.getExe figma; meta.description = "the front end's screens into Figma, crawled over a stack of its own on a copy of .local's data, gridded on a new page of figmaFile"; };
          prod-restore = { type = "app"; program = lib.getExe prodRestore; meta.description = "prod's SQLite files from their litestream replicas: <replica>=<path>…, GITOPS_DIR and DEVOPS_DIR set (docs/LOCAL.md)"; };
          queries-cache-sync = {
            type = "app";
            program = lib.getExe (pkgs.writeShellApplication {
              name = "queries-cache-sync";
              text = ''PANEL_BIN="''${PANEL_BIN:-${bin}/bin/panel}" exec ${lib.getExe queriesCacheSync} "$@"'';
            });
            meta.description = "a local state's queries cache (<state>: its panel.db and queries_history.db) and prod's, each given what the other lacks (docs/LOCAL.md)";
          };
          # Same service account locally, through impersonation, so a dry run reads with exactly the rights a tick has.
          guard = {
            type = "app";
            program = lib.getExe (pkgs.writeShellApplication {
              name = "guard";
              runtimeInputs = [ pkgs.google-cloud-sdk pkgs.gitMinimal pkgs.nix ];
              text = ''
                GUARD_EXPORTS=$(nix eval --json --file ${googleNix} --apply 'g: map (a: a.export.table) (builtins.filter (a: a.export != null) g.accounts)')
                GUARD_PROJECT=${guardProject}
                GOOGLE_OAUTH_ACCESS_TOKEN=$(gcloud auth print-access-token --impersonate-service-account=${guardSa})
                export GUARD_EXPORTS GUARD_PROJECT GOOGLE_OAUTH_ACCESS_TOKEN
                [ $# -gt 0 ] || set -- tick --dry-run
                exec ${guard}/bin/guard "$@"
              '';
            });
            meta.description = "what the guard's tick would set now, setting nothing; args go to `guard` (tick, read, plan <read.json>)";
          };
          # Idempotent: rerun after an account is added or a project newly billed to one, with every account's billing owner among gcloud's logins.
          guard-setup = {
            type = "app";
            program = lib.getExe (pkgs.writeShellApplication {
              name = "guard-setup";
              runtimeInputs = [ pkgs.google-cloud-sdk pkgs.jq pkgs.gnused ];
              text = ''
                P=${guardProject} R=${guardRegion} SA=${guardSa}
                exports='${guardExports (import ./nix/google.nix)}'
                readers='${builtins.toJSON (map (a: a.export.reader.file) (builtins.filter (a: a.export != null) (import ./nix/google.nix).accounts))}'
                gcloud services enable --project "$P" run.googleapis.com cloudscheduler.googleapis.com artifactregistry.googleapis.com \
                  billingbudgets.googleapis.com cloudbilling.googleapis.com cloudquotas.googleapis.com monitoring.googleapis.com \
                  serviceusage.googleapis.com cloudresourcemanager.googleapis.com bigquery.googleapis.com iamcredentials.googleapis.com
                gcloud iam service-accounts describe "$SA" --project "$P" >/dev/null 2>&1 ||
                  gcloud iam service-accounts create sa-guard --project "$P" --display-name "holds each Google account to its published hold"
                me=$(gcloud config get account)
                gcloud iam service-accounts add-iam-policy-binding "$SA" --project "$P" --member "user:$me" --role roles/iam.serviceAccountTokenCreator >/dev/null # `nix run .#guard`
                gcloud projects add-iam-policy-binding "$P" --member "serviceAccount:$SA" --role roles/run.invoker --condition None >/dev/null # Scheduler starts the job as the guard

                # Per account: the billing account's budgets, caps and links; each billed project's quotas, usage and billing link; the export's dataset.
                i=0
                for t in $(jq -r '.[]' <<<"$exports"); do
                  reader=$(jq -r --argjson i "$i" '.[$i]' <<<"$readers") i=$((i + 1))
                  reader=$(jq -r .client_email "''${reader/#\~/$HOME}") # the conductor publishes the account's definition as it
                  ds=''${t%.*} project=''${t%%.*} billing=$(sed -E 's/.*_v1_(\w{6})_(\w{6})_(\w{6})$/\1-\2-\3/' <<<"$t")
                  owner=$(for a in $(gcloud auth list --format 'value(account)'); do
                    if [ "$(CLOUDSDK_CORE_ACCOUNT=$a gcloud billing accounts describe "$billing" --format 'value(open)' 2>/dev/null)" = True ]; then echo "$a"; break; fi
                  done)
                  [ -n "$owner" ] || { echo "guard-deploy: $t: no gcloud login has its billing account $billing open" >&2; exit 1; }
                  export CLOUDSDK_CORE_ACCOUNT=$owner # not --account: on `gcloud billing accounts` that flag takes the billing account's place
                  gcloud billing accounts add-iam-policy-binding "$billing" --member "serviceAccount:$SA" --role roles/billing.admin >/dev/null
                  for p in $(gcloud billing projects list --billing-account "$billing" --format 'value(projectId)'); do
                    for role in roles/billing.projectManager roles/cloudquotas.admin roles/serviceusage.serviceUsageAdmin roles/monitoring.viewer roles/browser; do
                      gcloud projects add-iam-policy-binding "$p" --member "serviceAccount:$SA" --role "$role" --condition None >/dev/null
                    done
                  done
                  gcloud projects add-iam-policy-binding "$project" --member "serviceAccount:$SA" --role roles/bigquery.jobUser --condition None >/dev/null
                  bq show "''${ds/./:}.guard" >/dev/null 2>&1 ||
                    bq mk --table "''${ds/./:}.guard" tick:INTEGER,account:STRING,category:STRING,project:STRING,lever:STRING,allow_day:FLOAT,allow_month:FLOAT,real_day:FLOAT,real_month:FLOAT,setting:FLOAT,state:STRING,today:INTEGER,action:STRING,list:STRING
                  bq show "''${ds/./:}.definition" >/dev/null 2>&1 ||
                    bq mk --table "''${ds/./:}.definition" at:INTEGER,digest:STRING,definition:STRING
                  bq add-iam-policy-binding --member "serviceAccount:$reader" --role roles/bigquery.dataEditor "''${ds/./:}.definition" >/dev/null
                  acl=$(mktemp) # the dataset's access list: its IAM policy "requires allowlisting"
                  bq show --format=json "''${ds/./:}" | jq --arg sa "$SA" '{access: ((.access // []) + [{role: "WRITER", userByEmail: $sa}] | unique)}' >"$acl"
                  bq update --source "$acl" "''${ds/./:}" >/dev/null
                  rm "$acl"
                done
                unset CLOUDSDK_CORE_ACCOUNT

                gcloud artifacts repositories describe guard --project "$P" --location "$R" >/dev/null 2>&1 ||
                  gcloud artifacts repositories create guard --project "$P" --location "$R" --repository-format docker
                # A release tag's workflow (.github/workflows/guard.yml) deploys it, as the guard itself
                gcloud iam workload-identity-pools describe github --project "$P" --location global >/dev/null 2>&1 ||
                  gcloud iam workload-identity-pools create github --project "$P" --location global
                flags=(--issuer-uri https://token.actions.githubusercontent.com --attribute-mapping "google.subject=assertion.sub,attribute.repository_id=assertion.repository_id"
                  --attribute-condition "assertion.repository_id == '${guardRepoId}' && assertion.ref.startsWith('refs/tags/v')")
                if gcloud iam workload-identity-pools providers describe site-conductor --project "$P" --location global --workload-identity-pool github >/dev/null 2>&1; then
                  gcloud iam workload-identity-pools providers update-oidc site-conductor --project "$P" --location global --workload-identity-pool github "''${flags[@]}"
                else
                  gcloud iam workload-identity-pools providers create-oidc site-conductor --project "$P" --location global --workload-identity-pool github "''${flags[@]}"
                fi
                gcloud iam service-accounts add-iam-policy-binding "$SA" --project "$P" --role roles/iam.workloadIdentityUser \
                  --member "principalSet://iam.googleapis.com/projects/$(gcloud projects describe "$P" --format 'value(projectNumber)')/locations/global/workloadIdentityPools/github/attribute.repository_id/${guardRepoId}" >/dev/null
                gcloud iam service-accounts add-iam-policy-binding "$SA" --project "$P" --member "serviceAccount:$SA" --role roles/iam.serviceAccountUser >/dev/null # its job runs as itself
                for role in roles/run.developer roles/artifactregistry.writer; do
                  gcloud projects add-iam-policy-binding "$P" --member "serviceAccount:$SA" --role "$role" --condition None >/dev/null
                done
                run="https://run.googleapis.com/v2/projects/$P/locations/$R/jobs/guard:run"
                if gcloud scheduler jobs describe guard --project "$P" --location "$R" >/dev/null 2>&1; then verb=update; else verb=create; fi
                gcloud scheduler jobs "$verb" http guard --project "$P" --location "$R" --schedule '*/15 * * * *' \
                  --uri "$run" --http-method POST --oauth-service-account-email "$SA"
              '';
            });
            meta.description = "the guard's service account, its rights on each account in nix/google.nix (granted as its billing owner), the export's tables, its schedule, and the release tag's way in to deploy it: once, and after an account is added";
          };
          # What a release tag's workflow runs (.github/workflows/guard.yml), as the guard
          guard-deploy = {
            type = "app";
            program = lib.getExe (pkgs.writeShellApplication {
              name = "guard-deploy";
              runtimeInputs = [ pkgs.google-cloud-sdk pkgs.skopeo ];
              text = ''
                P=${guardProject} R=${guardRegion}
                image="$R-docker.pkg.dev/$P/guard/guard:$(basename ${guardImage} | cut -c1-32)"
                skopeo copy --insecure-policy --dest-creds "oauth2accesstoken:$(gcloud auth print-access-token)" docker-archive:${guardImage} "docker://$image"
                gcloud run jobs deploy guard --project "$P" --region "$R" --image "$image" --service-account ${guardSa} --max-retries 0 --task-timeout 300s
                gcloud run jobs execute guard --project "$P" --region "$R" --wait
              '';
            });
            meta.description = "the guard to Cloud Run from this commit, then a tick of it";
          };
          # What a release tag's workflow runs first (.github/workflows/custody.yml), as custody's deployer; the
          # conductor's pods refuse to serve until custody answers them, so a rollout waits on it.
          custody-deploy = { type = "app"; program = lib.getExe custodyDeploy; meta.description = "custody to Cloud Run from this commit"; };
          # Idempotent; as the guard's project's owner, with ssh to prod (PROD_SSH) for the cluster's token keys. Rerun
          # after the cluster's service-account signing key changes: the provider holds its keys, not a URL to them.
          custody-setup = {
            type = "app";
            program = lib.getExe (pkgs.writeShellApplication {
              name = "custody-setup";
              runtimeInputs = [ pkgs.google-cloud-sdk pkgs.jq pkgs.openssh ];
              text = ''
                P=${guardProject} R=${guardRegion} N=${googleProjectNumber}
                gcloud services enable --project "$P" cloudkms.googleapis.com run.googleapis.com artifactregistry.googleapis.com \
                  iam.googleapis.com iamcredentials.googleapis.com sts.googleapis.com logging.googleapis.com monitoring.googleapis.com
                account() { gcloud iam service-accounts describe "$1@$P.iam.gserviceaccount.com" --project "$P" >/dev/null 2>&1 ||
                  gcloud iam service-accounts create "$1" --project "$P" --display-name "$2"; }
                account sa-custody "custody: the one user of the key people's credentials are wrapped under"
                account sa-custody-caller "the conductor's pod, federated: custody's one caller"
                account sa-custody-deploy "a release tag's workflow: deploys custody"

                # The key: software, rotated; custody's alone to use, and never exported
                gcloud kms keyrings describe custody --project "$P" --location "$R" >/dev/null 2>&1 ||
                  gcloud kms keyrings create custody --project "$P" --location "$R"
                gcloud kms keys describe credentials --keyring custody --project "$P" --location "$R" >/dev/null 2>&1 ||
                  gcloud kms keys create credentials --keyring custody --project "$P" --location "$R" --purpose encryption \
                    --rotation-period 90d --next-rotation-time "$(date -u -d '+90 days' +%Y-%m-%dT%H:%M:%SZ)"
                gcloud kms keys add-iam-policy-binding credentials --keyring custody --project "$P" --location "$R" \
                  --member "serviceAccount:${custodySa}" --role roles/cloudkms.cryptoKeyEncrypterDecrypter >/dev/null

                # The cluster's tokens: the provider holds the keys they are signed with (k3s' issuer is not public)
                jwks=$(mktemp)
                ssh -o BatchMode=yes "${prodSsh}" 'sudo -n k3s kubectl get --raw /openid/v1/jwks' >"$jwks"
                issuer=$(ssh -o BatchMode=yes "${prodSsh}" 'sudo -n k3s kubectl get --raw /.well-known/openid-configuration' | jq -er .issuer)
                gcloud iam workload-identity-pools describe cluster --project "$P" --location global >/dev/null 2>&1 ||
                  gcloud iam workload-identity-pools create cluster --project "$P" --location global --display-name "prod's k3s"
                flags=(--issuer-uri "$issuer" --jwk-json-path "$jwks" --allowed-audiences "${contract.deploy.identity.audience}"
                  --attribute-mapping "google.subject=assertion.sub" --attribute-condition "assertion.sub == '${custodySubject}'")
                if gcloud iam workload-identity-pools providers describe rpi5 --project "$P" --location global --workload-identity-pool cluster >/dev/null 2>&1; then
                  gcloud iam workload-identity-pools providers update-oidc rpi5 --project "$P" --location global --workload-identity-pool cluster "''${flags[@]}"
                else
                  gcloud iam workload-identity-pools providers create-oidc rpi5 --project "$P" --location global --workload-identity-pool cluster "''${flags[@]}"
                fi
                rm "$jwks"
                gcloud iam service-accounts add-iam-policy-binding ${custodyCaller} --project "$P" --role roles/iam.workloadIdentityUser \
                  --member "principal://iam.googleapis.com/projects/$N/locations/global/workloadIdentityPools/cluster/subject/${custodySubject}" >/dev/null

                # A release tag deploys it, as its deployer: through the guard's GitHub pool, its run.developer on custody alone
                gcloud iam service-accounts add-iam-policy-binding ${custodyDeployer} --project "$P" --role roles/iam.workloadIdentityUser \
                  --member "principalSet://iam.googleapis.com/projects/$N/locations/global/workloadIdentityPools/github/attribute.repository_id/${guardRepoId}" >/dev/null
                gcloud iam service-accounts add-iam-policy-binding ${custodySa} --project "$P" --member "serviceAccount:${custodyDeployer}" --role roles/iam.serviceAccountUser >/dev/null
                gcloud artifacts repositories describe custody --project "$P" --location "$R" >/dev/null 2>&1 ||
                  gcloud artifacts repositories create custody --project "$P" --location "$R" --repository-format docker
                gcloud artifacts repositories add-iam-policy-binding custody --project "$P" --location "$R" \
                  --member "serviceAccount:${custodyDeployer}" --role roles/artifactregistry.writer >/dev/null
                gcloud run services describe custody --project "$P" --region "$R" >/dev/null 2>&1 || ${lib.getExe custodyDeploy}
                gcloud run services add-iam-policy-binding custody --project "$P" --region "$R" --member "serviceAccount:${custodyDeployer}" --role roles/run.developer >/dev/null
                gcloud run services add-iam-policy-binding custody --project "$P" --region "$R" --member "serviceAccount:${custodyCaller}" --role roles/run.invoker >/dev/null

                # The audit: custody's lines kept a year past anyone's reach (a locked bucket's retention never shortens)
                gcloud logging buckets describe custody-audit --project "$P" --location global >/dev/null 2>&1 ||
                  gcloud logging buckets create custody-audit --project "$P" --location global --retention-days 400
                [ "$(gcloud logging buckets describe custody-audit --project "$P" --location global --format 'value(locked)')" = True ] ||
                  echo y | gcloud logging buckets update custody-audit --project "$P" --location global --locked # --quiet answers its irreversible-lock prompt no
                filter='resource.type="cloud_run_revision" AND resource.labels.service_name="custody" AND jsonPayload.audit:*'
                if gcloud logging sinks describe custody-audit --project "$P" >/dev/null 2>&1; then verb=update; else verb=create; fi
                gcloud logging sinks "$verb" custody-audit "logging.googleapis.com/projects/$P/locations/global/buckets/custody-audit" --project "$P" --log-filter "$filter"
                # Every refusal and failure of custody's (severity ERROR) mails whoever runs this
                me=$(gcloud config get account)
                channel=$(gcloud beta monitoring channels list --project "$P" --filter "type=email AND labels.email_address=$me" --format 'value(name)' | head -n1)
                [ -n "$channel" ] || channel=$(gcloud beta monitoring channels create --project "$P" --type email --display-name "custody: $me" \
                  --channel-labels "email_address=$me" --format 'value(name)')
                policy=$(mktemp)
                jq -n --arg channel "$channel" '{
                  displayName: "custody refused or failed",
                  combiner: "OR",
                  conditions: [{ displayName: "an ERROR line of custody", conditionMatchedLog: {
                    filter: "resource.type=\"cloud_run_revision\" AND resource.labels.service_name=\"custody\" AND severity>=ERROR" } }],
                  alertStrategy: { notificationRateLimit: { period: "300s" } },
                  notificationChannels: [$channel]
                }' >"$policy"
                existing=$(gcloud alpha monitoring policies list --project "$P" --filter 'displayName="custody refused or failed"' --format 'value(name)' | head -n1)
                if [ -n "$existing" ]; then
                  gcloud alpha monitoring policies update "$existing" --project "$P" --policy-from-file "$policy"
                else
                  gcloud alpha monitoring policies create --project "$P" --policy-from-file "$policy"
                fi
                rm "$policy"
              '';
            });
            meta.description = "custody's key, its service accounts, the cluster's way in, its first deploy and a release tag's, its locked audit and alert: once, and after the cluster's signing key changes";
          };
          local-stack = { type = "app"; program = lib.getExe localStack; meta.description = "the conductor, its Grafana, sites_panel, review_archive and the landings, wired together on this machine (docs/LOCAL.md)"; };
        };

        packages = {
          default = bin;
          inherit bin frontend placementOverlay guard custody;
        } // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux (containerStd.packages // { guard-image = guardImage; custody-image = custodyImage; grafana-server = grafanaServer; inherit orbita; mlx = multilogin.mlx; phone-tools = multilogin.phoneTools; });

        containers = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux containers;

        # local-stack's under GITHUB_ACTIONS: CI builds and serves the stack, never develops it
        devShells.ci = pkgs.mkShell {
          inherit stdenv;
          inherit (rs.ciShell) shellHook;
          packages = rs.ciShell.packages ++ stackPackages ++ js.enabledPackages;
          env = localEnv;
        };
        devShells.default =
          with pkgs;
          mkShell {
            inherit stdenv;
            shellHook =
              pre-commit-check.shellHook
              + combined.shellHook
              + ''
                cp -f ${(v_flakes.files.treefmt) { inherit pkgs; }} ./.treefmt.toml
                cp -f ${(v_flakes.files.gitattributes) { inherit pkgs; lfs = false; }} ./.gitattributes
              '';

            packages = stackPackages ++ [
              sqlite # inspecting the database
              rust
              testTimeline
              figma # `nix run .#figma` without its ~8s of evaluation
              google-cloud-sdk # the logins guard-setup and custody-setup act as
              headlessShell # MAPS_PACK_CHROMIUM=$(command -v chrome-headless-shell)
            ] ++ pre-commit-check.enabledPackages ++ combined.enabledPackages;

            env = localEnv // playwrightEnv // {
              RUST_BACKTRACE = 1;
              RUST_LIB_BACKTRACE = 0;
            };
          };
      }
    );
}

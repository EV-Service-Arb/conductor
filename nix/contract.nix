# The conductor's deploy contract, beside what `container.implement` records; a file of its own for crates/server/tests/it/contract.rs.
let
  # the files read at boot: the config (/etc/settings/sa_conductor.json) and each Google account's secret slots,
  # which a config that names them cannot load without (devops builds both from google_env.nix); banking's CA and
  # the conductor's client certificate and key, mounted at /etc/settings/<KEY>, the SCOPE_LEDGER_TLS_*_PEM_FILE paths
  configSecretEnv = {
    "sa_conductor.json" = "required";
    SCOPE_LEDGER_TLS_CA_PEM = "required";
    SCOPE_LEDGER_TLS_CERT_PEM = "required";
    SCOPE_LEDGER_TLS_KEY_PEM = "required";
  } // builtins.mapAttrs (_: _: "required") (import ./google_env.nix "SA_GOOGLE").vars;
in
{
  inherit configSecretEnv;
  # Every key of its Secret it reads; the rest of the "required" ones are Settings::required_var_names("production").
  secretEnv = configSecretEnv // {
    PANEL_DATA_KEY = "required";
    RP_CLIENT_SECRET_SA = "required";
    PANEL_ASSERTION_KEY = "required";
    SENTRY_DSN = "optional";
    # needs the forward (it sends sites' notes)
    TELEGRAM_BOT_TOKEN = "optional";
    # alerts by mail; SMTP_HOST, SMTP_USERNAME and MAIL_FROM are the container's own env
    SMTP_PASSWORD = "optional";
    # GoLogin's browsers; unset, its routes answer 503
    GOLOGIN_TOKEN = "optional";
    # DataForSEO's account (a Maps pack's, when MAPS_PACK names it; keyword data's; AI answers'), with DATAFORSEO_LOGIN and DATAFORSEO_ORIGIN
    DATAFORSEO_PASSWORD = "optional";
    # where the browser that reads Maps leaves from (`direct`, or a proxy's URL), with MAPS_PACK_CHROMIUM and MAPS_PACK_PROFILE
    MAPS_PACK_PROXY = "optional";
    # the in-page assistant's models: a Claude subscription, and an OpenAI key asked when that does not answer
    CLAUDE_CODE_OAUTH_TOKEN = "optional";
    PANEL_OPENAI_KEY = "optional";
  };

  # What the deploy must provide, beyond what `container.implement` records: plain data on the contract,
  # read by the devops generator. crates/server/tests/it/contract.rs holds it to the binary's `--print-*`.
  deploy = {
    # With secretEnv's "required" from the binary's settings, Settings::required_var_names("production"): the pod
    # exits 78 without any of them. PANEL_DB_PATH and PANEL_HISTORY_DB_PATH are the container's own env (the flake's).
    requiredEnv = [ "PANEL_DB_PATH" "PANEL_HISTORY_DB_PATH" "PANEL_CUSTODY_URL" "PANEL_CUSTODY_TOKEN_FILE" "PANEL_CUSTODY_PROVIDER" "PANEL_CUSTODY_CALLER" "PANEL_PUBLIC_ORIGIN" "CONCIERGE_PUBLIC_ORIGIN" "CONCIERGE_GRPC_ADDR" "PANEL_REVIEW_ARCHIVE_URL" "PANEL_PLAYBOOK_URL" "PANEL_SITES_URL" "CREDITS_START_CAP_MULTIPLE" "SCOPE_LEDGER_ADDR" "SCOPE_LEDGER_TLS_CA_PEM_FILE" "SCOPE_LEDGER_TLS_CERT_PEM_FILE" "SCOPE_LEDGER_TLS_KEY_PEM_FILE" "MANDATE_CAP_PER_OP" "MANDATE_CAP_24H" ];
    optionalEnv = [
      "TELEGRAM_BOT_USERNAME"
      "TELEGRAM_LOCALE"
      # alerts by mail, with SMTP_PASSWORD (SMTP_PORT 587 by default); the rest is the container's own env
      "SMTP_HOST"
      "SMTP_PORT"
      "SMTP_USERNAME"
      "MAIL_FROM"
      # $0.015 and $0.50 by default, in millionths
      "CREDITS_DAILY"
      "CREDITS_CAP"
      # the gmails' browsers: the runner (sa_browsers), GoLogin by its token, Multilogin each person's own;
      # unset, their routes answer 503
      "PANEL_BROWSERS_URL"
      # DataForSEO, with DATAFORSEO_PASSWORD: its login, and its API's or its sandbox's origin
      "DATAFORSEO_LOGIN"
      "DATAFORSEO_ORIGIN"
      # what answers a Maps pack scan (dataforseo, browser); unset, the launcher says there is none
      "MAPS_PACK"
      # the browser that reads Maps, with MAPS_PACK_PROXY: its Chromium, its profiles' directory
      "MAPS_PACK_CHROMIUM"
      "MAPS_PACK_PROFILE"
    ];
    # Custody (docs/ARCHITECTURE.md, Custody) knows the pod by a token the kubelet projects into it, of this
    # audience, under this service account: no secret of the conductor's opens a person's credential. The
    # custody variables above are the image's own.
    identity = {
      serviceAccount = "conductor";
      audience = "https://iam.googleapis.com/projects/457304112528/locations/global/workloadIdentityPools/cluster/providers/rpi5";
      path = "/var/run/secrets/custody/token";
    };
    ingress = {
      # in-cluster only, by service DNS: the landings' and bots' ingest, the landings' review kit
      # (docs/ARCHITECTURE.md, Deploy requirements)
      excludePathPrefixes = [ "/api/ingest" "/api/kit" ];
      # per client IP at the edge; the conductor bounds concurrency, not who calls. /api/hooks/booking:
      # the booking providers' webhooks, forwarded to sites (public, signature-checked there).
      # /mcp/register: open to everyone, so this is its only guard.
      rateLimitPathPrefixes = [ "/auth" "/api/alerts" "/api/csp" "/api/hooks/booking" "/mcp/register" "/mcp/authorize" "/mcp/token" ];
    };
    egress = {
      # concierge's gRPC and banking's ScopeLedger, at the addresses they name
      grpcEnv = [ "CONCIERGE_GRPC_ADDR" "SCOPE_LEDGER_ADDR" ];
      # the Bot API; the Places API (the accounts' Places keys); GoLogin's (GOLOGIN_TOKEN) and
      # Multilogin's (people's own tokens) APIs; the Claude API (CLAUDE_CODE_OAUTH_TOKEN) and its sign-in;
      # OpenAI's (PANEL_OPENAI_KEY, and people's own keys); DataForSEO's API and sandbox (DATAFORSEO_ORIGIN)
      # alerts: the mail relay, Discord, Slack; a push service or a person's own webhook, any https host
      # the meters' baseline: each account's billing export, its service account's token
      # custody, and Google's STS and IAM credentials the pod's token is exchanged at for its ID token
      # a gmail's inbox, at whatever public host its owner set (crates/panel/src/imap.rs); its replies
      # to Google, over smtp.gmail.com (crates/panel/src/smtp.rs)
      ports = [ 993 465 ];
      hosts = [ "api.telegram.org:443" "places.googleapis.com:443" "geocode.googleapis.com:443" "api.gologin.com:443" "api.multilogin.com:443" "bigquery.googleapis.com:443" "oauth2.googleapis.com:443" "api.anthropic.com:443" "platform.claude.com:443" "api.openai.com:443" "api.dataforseo.com:443" "sandbox.dataforseo.com:443" "www.google.com:443" "consent.google.com:443" "discord.com:443" "hooks.slack.com:443" "smtp.gmail.com:587" "custody-457304112528.europe-west1.run.app:443" "sts.googleapis.com:443" "iamcredentials.googleapis.com:443" ];
    };
  };

  # What the conductor serves to its peers, by endpoint: devops builds a consumer's URL from it.
  provides = {
    ingest = "/api/ingest/v1/events";
    # the landings' review kit pages (docs/ARCHITECTURE.md, Review kit)
    kit = "/api/kit/v1";
  };
  # The services the forward reaches (docs/ARCHITECTURE.md, Forward), by contract name: devops
  # sets each variable to the peer's in-cluster origin and opens the egress to it.
  consumes = {
    PANEL_SITES_URL = "sites_panel";
    PANEL_REVIEW_ARCHIVE_URL = "review_archive";
    PANEL_PLAYBOOK_URL = "playbook";
  };
}

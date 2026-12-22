#!/usr/bin/env bash
# Cheers connector installer (host pairing — mode 2).
#
# Canonical use (code via env, NEVER on the command line / URL):
#   CHEERS_PAIRING_CODE='agbpair_…' bash <(curl -fsSL https://<host>/api/v1/install.sh)
#   ^ note the LEADING SPACE: with `HISTCONTROL=ignorespace` the code stays out
#     of your shell history. The code is single-use and expires in ~15 min.
#
# What it does: redeems the one-time code over the API → receives a fresh
# host credential + a ready connector config → writes both (credential to a 0600
# sidecar) → installs a keep-alive service (launchd/systemd) → starts it.
#
# Env knobs:
#   CHEERS_PAIRING_CODE  the one-time code (required; prompted if a TTY)
#   CHEERS_API_BASE      gateway API base; default injected at serve time
#   CHEERS_CONNECTOR_BIN path to cce-acp-connector (else found on PATH, else a
#                        prebuilt release binary is downloaded for this platform)
#   CHEERS_CONNECTOR_REPO     GitHub owner/repo for releases (default haowei2000/Cheers)
#   CHEERS_CONNECTOR_VERSION  connector version, e.g. 0.1.37 (default: newest
#                        connector-v* GitHub release — NOT releases/latest, which
#                        points at the desktop app)
#   CHEERS_INSTALL_DAEMON=0  skip the launchd/systemd unit (just write + start)
#   CHEERS_AUTO_UPDATE=1 enable signed self-update in the written config
#                        (only applied when this script downloaded the binary,
#                        i.e. it is provably >= 0.1.27 — older binaries reject
#                        configs containing the [update] section)
#   ANTHROPIC_API_KEY / CLAUDE_CODE_OAUTH_TOKEN / OPENAI_API_KEY / CODEX_API_KEY
#                        when set in this shell, copied into a 0600 sidecar and
#                        wired into the keep-alive unit so the ACP child sees them
#                        (interactive exports alone never reach systemd/launchd)
set -euo pipefail

API_BASE="${CHEERS_API_BASE:-__CHEERS_API_BASE__}"
MIN_CONNECTOR_VERSION="${CHEERS_MIN_CONNECTOR_VERSION:-__CHEERS_MIN_CONNECTOR_VERSION__}"
CONFIG_DIR="${CHEERS_CONFIG_DIR:-$HOME/.cheers}"

die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }
info() { printf '\033[1;36m▸\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!\033[0m %s\n' "$*" >&2; }

# Detect an un-substituted placeholder. The serve-time replace is a global
# string substitution, so the sentinel here is split into two literals that
# never form the contiguous token — only the assignment above gets rewritten.
_PLACEHOLDER='__CHEERS''_API_BASE__'
if [ -z "$API_BASE" ] || [ "$API_BASE" = "$_PLACEHOLDER" ]; then
  die "CHEERS_API_BASE is not set. Re-run with CHEERS_API_BASE=https://<host>/api/v1"
fi
# Same split-literal trick for the config-schema floor the gateway injects.
# Unlike the API base this one is advisory: running this file straight out of a
# checkout (no substitution) skips the version guards instead of refusing.
if [ "$MIN_CONNECTOR_VERSION" = '__CHEERS''_MIN_CONNECTOR_VERSION__' ]; then
  MIN_CONNECTOR_VERSION=""
fi

# Mirror of the gateway's connector_version_below_floor: true only when $1 is a
# semver triple strictly older than the floor. A non-triple is NOT "below" here
# — callers treat an unknown version separately, because connectors released
# before `--version` existed cannot report one and are not necessarily old.
version_below_floor() {
  [ -n "$MIN_CONNECTOR_VERSION" ] || return 1
  printf '%s\n%s\n' "$1" "$MIN_CONNECTOR_VERSION" | python3 -c '
import sys
def triple(s):
    parts = s.strip().lstrip("v").split(".")
    if len(parts) != 3:
        return None
    try:
        return tuple(int(p) for p in parts)
    except ValueError:
        return None
lines = sys.stdin.read().splitlines()
have = triple(lines[0]) if len(lines) > 0 else None
floor = triple(lines[1]) if len(lines) > 1 else None
sys.exit(0 if have and floor and have < floor else 1)
'
}

# Best-effort version probe; empty when the binary predates the `--version`
# flag, which the caller must not confuse with "too old". The trailing `|| true`
# is load-bearing: a binary that rejects --version makes grep exit non-zero, and
# under `set -e` + pipefail that would abort the script at the caller's
# HAVE_VER="$(...)" assignment rather than yielding the empty "unknown".
connector_version() {
  "$1" --version </dev/null 2>/dev/null \
    | head -1 | tr -d '\r' | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -1 || true
}

command -v curl >/dev/null 2>&1 || die "curl is required"
command -v python3 >/dev/null 2>&1 || die "python3 is required (used to parse JSON safely)"

# ── 1. resolve the one-time code (env, then TTY prompt — never an argument) ────
CODE="${CHEERS_PAIRING_CODE:-}"
if [ -z "$CODE" ]; then
  if [ -t 0 ]; then
    printf 'Host pairing code (agbpair_…): ' >&2
    read -rs CODE; printf '\n' >&2
  fi
fi
[ -n "$CODE" ] || die "no pairing code (set CHEERS_PAIRING_CODE)"

# ── 2. redeem (single-use, over the API). Response holds credential + config. ─
info "redeeming host pairing code at $API_BASE …"
RESP_FILE="$(mktemp)"
trap 'rm -f "$RESP_FILE"' EXIT
# Code goes in the JSON body, never the URL/argv. --fail-with-body keeps the
# opaque 400 message; we don't echo the code on any path.
DEVICE_NAME="${CHEERS_DEVICE_NAME:-$(hostname 2>/dev/null || printf 'Unnamed terminal')}"
if ! python3 -c 'import json,sys; print(json.dumps({"pairing_code":sys.argv[1],"device_name":sys.argv[2]}))' "$CODE" "$DEVICE_NAME" \
    | curl -fsS -X POST "$API_BASE/hosts/redeem" \
        -H 'Content-Type: application/json' --data-binary @- > "$RESP_FILE"; then
  die "pairing failed — code invalid, expired, already used, or gateway unreachable"
fi

field() { python3 -c 'import sys,json; sys.stdout.write(str(json.load(open(sys.argv[1])).get(sys.argv[2],"")))' "$RESP_FILE" "$1"; }
ACCOUNT_ID="$(field account_id)"
CREDENTIAL_FILE="$(field credential_file)" # relative, e.g. secrets/codex.token
CONTROL_URL="$(field control_url)"
AGENT_TYPE="$(field agent_type)"
[ -n "$ACCOUNT_ID" ] && [ -n "$CREDENTIAL_FILE" ] || die "unexpected redeem response"

CONFIG_FILE="$CONFIG_DIR/cheers-daemon.$ACCOUNT_ID.toml"
CREDENTIAL_PATH="$CONFIG_DIR/$CREDENTIAL_FILE"

# ── 3. write config + credential (straight to a 0600 file, never a var) ───────
mkdir -p "$CONFIG_DIR/workspace" "$(dirname "$CREDENTIAL_PATH")"
python3 -c 'import sys,json; sys.stdout.write(json.load(open(sys.argv[1]))["config_toml"])' "$RESP_FILE" > "$CONFIG_FILE"
umask 077
python3 -c 'import sys,json; sys.stdout.write(json.load(open(sys.argv[1]))["credential"])' "$RESP_FILE" > "$CREDENTIAL_PATH"
chmod 600 "$CREDENTIAL_PATH"
info "wrote config → $CONFIG_FILE"
info "wrote host credential → $CREDENTIAL_PATH (chmod 600)"

# ── 3a. capture agent vendor credentials for the keep-alive unit ─────────────
# systemd/launchd do not see interactive-shell exports. Persist any keys present
# in THIS installer environment into a 0600 sidecar; the unit loads it so the
# connector → ACP child (policy.env.allow) can authenticate without a browser.
AGENT_ENV_FILE="$CONFIG_DIR/secrets/$ACCOUNT_ID.env"
AGENT_ENV_WRITTEN=0
if python3 - "$AGENT_ENV_FILE" <<'PY'
import json, os, sys
path = sys.argv[1]
keys = [
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
]
lines = []
for k in keys:
    v = os.environ.get(k) or ""
    if not v.strip():
        continue
    if any(c in v for c in " \t\n\"'\\#"):
        lines.append(f"{k}={json.dumps(v)}")
    else:
        lines.append(f"{k}={v}")
if not lines:
    sys.exit(2)
open(path, "w").write("\n".join(lines) + "\n")
sys.exit(0)
PY
then
  chmod 600 "$AGENT_ENV_FILE"
  AGENT_ENV_WRITTEN=1
  info "wrote agent credentials → $AGENT_ENV_FILE (chmod 600; loaded by keep-alive unit)"
else
  rm -f "$AGENT_ENV_FILE"
  AGENT_ENV_FILE=""
  case "$AGENT_TYPE" in
    claude|claude-acp|codex|codex-acp)
      info "tip: for headless API-key auth, re-run with ANTHROPIC_API_KEY / OPENAI_API_KEY exported so the service env gets it (shell-only export will not reach systemd/launchd)"
      ;;
  esac
fi

# ── 4. locate (or download) the connector binary ──────────────────────────────
BIN="${CHEERS_CONNECTOR_BIN:-}"
BIN_FROM_ENV=0
if [ -n "$BIN" ]; then
  BIN_FROM_ENV=1
else
  BIN="$(command -v cce-acp-connector 2>/dev/null || true)"
fi
# Schema/binary skew guard, host side (#539). The download proxy already
# refuses below-floor releases, but a connector that was ALREADY on this box
# never goes through it — and it still has to parse the config written below,
# whose [bridge] table is deny_unknown_fields. An older binary rejects the whole
# file, so the keep-alive service crash-loops with no obvious cause.
if [ -n "$BIN" ] && [ -n "$MIN_CONNECTOR_VERSION" ]; then
  HAVE_VER="$(connector_version "$BIN")"
  if [ -z "$HAVE_VER" ]; then
    info "connector at $BIN predates --version; cannot verify it meets the $MIN_CONNECTOR_VERSION config floor"
  elif version_below_floor "$HAVE_VER"; then
    if [ "$BIN_FROM_ENV" = "1" ]; then
      die "CHEERS_CONNECTOR_BIN points at connector $HAVE_VER, older than this gateway's config-schema floor $MIN_CONNECTOR_VERSION — it cannot parse the config this installer writes. Upgrade it, or unset CHEERS_CONNECTOR_BIN to download a current binary."
    fi
    info "connector $HAVE_VER on PATH is below this gateway's floor $MIN_CONNECTOR_VERSION — downloading a current binary instead"
    BIN=""
  fi
fi
# Not on PATH → fetch a prebuilt binary. SAME-ORIGIN first: this host provably
# reaches the gateway (install.sh came from it) while GitHub may be firewalled;
# the gateway proxies the release asset through. GitHub is the fallback. A
# downloaded binary must pass a RUN CHECK before we accept it — a binary built
# against a newer glibc "downloads fine" and then crash-loops the keep-alive
# service (seen in the wild: GLIBC_2.39 binary on Ubuntu 22.04 / glibc 2.35).
if [ -z "$BIN" ]; then
  REPO="${CHEERS_CONNECTOR_REPO:-haowei2000/Cheers}"
  VER="${CHEERS_CONNECTOR_VERSION:-latest}"
  os="$(uname -s)"; arch="$(uname -m)"
  case "$os" in Darwin) os=darwin ;; Linux) os=linux ;; *) os="" ;; esac
  case "$arch" in arm64|aarch64) arch=arm64 ;; x86_64|amd64) arch=amd64 ;; *) arch="" ;; esac
  if [ -n "$os" ] && [ -n "$arch" ]; then
    ASSET="cce-acp-connector-$os-$arch"
    DEST="$CONFIG_DIR/bin/cce-acp-connector"
    mkdir -p "$CONFIG_DIR/bin"
    # Same-origin FIRST: hosts that can reach this gateway may not reach GitHub
    # at all (firewalled / black-holed). Do not query api.github.com until the
    # gateway proxy has been tried — otherwise onboarding stalls on a timeout.
    info "downloading connector binary ($os/$arch) from $API_BASE/connector/download/$ASSET …"
    if curl -fsSL "$API_BASE/connector/download/$ASSET" -o "$DEST" && [ -s "$DEST" ]; then
      chmod +x "$DEST"
      if RUN_ERR="$("$DEST" --help </dev/null 2>&1 >/dev/null)"; then
        BIN="$DEST"
        BIN_DOWNLOADED=1
        info "installed connector → $BIN"
      else
        info "downloaded binary does not run here (${RUN_ERR:-unknown error}) — trying GitHub"
        rm -f "$DEST"
      fi
    else
      rm -f "$DEST"
    fi
    if [ -z "$BIN" ]; then
      # GitHub's /releases/latest is the desktop app (make_latest:false on
      # connector tags). Resolve the newest connector-v* tag when VER=latest.
      if [ "$VER" = "latest" ]; then
        VER="$(curl -fsSL --max-time 15 "https://api.github.com/repos/$REPO/releases?per_page=40" \
          | python3 -c '
import json,sys
try:
    rels=json.load(sys.stdin)
except Exception:
    sys.exit(0)
for r in rels:
    t=(r.get("tag_name") or "")
    if t.startswith("connector-v") and not r.get("draft") and not r.get("prerelease"):
        print(t[len("connector-v"):]); break
' 2>/dev/null || true)"
        [ -n "$VER" ] || VER="latest"
      fi
      if [ "$VER" != "latest" ]; then
        # Mirror the download proxy's floor check (#539): this path reaches
        # GitHub directly, so a pin below the floor would otherwise sidestep
        # the server-side guard entirely.
        if version_below_floor "$VER"; then
          die "CHEERS_CONNECTOR_VERSION=$VER is below this gateway's config-schema floor $MIN_CONNECTOR_VERSION — that binary cannot parse the config this installer writes"
        fi
        GH_URL="https://github.com/$REPO/releases/download/connector-v$VER/$ASSET"
        info "downloading connector binary ($os/$arch) from $GH_URL …"
        if curl -fsSL --max-time 120 "$GH_URL" -o "$DEST" && [ -s "$DEST" ]; then
          chmod +x "$DEST"
          if RUN_ERR="$("$DEST" --help </dev/null 2>&1 >/dev/null)"; then
            BIN="$DEST"
            BIN_DOWNLOADED=1
            info "installed connector → $BIN"
          else
            info "downloaded binary does not run here (${RUN_ERR:-unknown error})"
            rm -f "$DEST"
          fi
        else
          rm -f "$DEST"
        fi
      fi
    fi
    [ -n "$BIN" ] || info "no usable prebuilt binary for $os/$arch (will fall back to build instructions)"
  fi
fi

# ── 4a. opt-in signed self-update (CHEERS_AUTO_UPDATE=1) ──────────────────────
# Only when THIS script downloaded the binary: a fresh release download is
# provably >= 0.1.27 and parses [update]; a PATH/user-supplied binary may be
# older and would crash-loop on a config containing the section.
if [ "${CHEERS_AUTO_UPDATE:-0}" = "1" ]; then
  if [ "${BIN_DOWNLOADED:-0}" = "1" ]; then
    python3 - "$CONFIG_FILE" <<'PYUP'
import sys
path = sys.argv[1]
text = open(path).read()
commented = "# [update]\n# auto = true"
if "[update]" in text.replace(commented, ""):
    pass  # already enabled
elif commented in text:
    text = text.replace(commented, "[update]\nauto = true", 1)
else:
    text += "\n[update]\nauto = true\n"
open(path, "w").write(text)
PYUP
    info "signed self-update ENABLED ([update] auto = true)"
  else
    info "WARNING: CHEERS_AUTO_UPDATE=1 ignored — using a pre-existing binary that may predate 0.1.27; update it first, then set [update] auto = true in $CONFIG_FILE"
  fi
fi

if [ -z "$BIN" ]; then
  cat >&2 <<EOF

  Config and token are in place, but no connector binary was found and none could
  be downloaded for this platform. Build it once:
      git clone https://github.com/haowei2000/Cheers && cd Cheers/packages/cheers-acp-connector-rs
      cargo build --release    # → target/release/cce-acp-connector
  then re-run with CHEERS_CONNECTOR_BIN=/path/to/cce-acp-connector, or start by hand:
      cce-acp-connector start --config "$CONFIG_FILE" --name "$ACCOUNT_ID"
EOF
  exit 0
fi
info "connector binary: $BIN"

# ── 4c. the ACP agent adapter the config references must exist ────────────────
# The generated config spawns an agent adapter (adapter.command — e.g.
# `claude-agent-acp` for agent_type=claude). It is NOT shipped with the
# connector, and a keep-alive unit whose adapter is missing just crash-loops.
# Resolve it to an ABSOLUTE path in the config (launchd/systemd don't see a
# login-shell PATH), auto-installing the known npm adapter when possible;
# otherwise skip the keep-alive install and say exactly how to finish. npm ACP
# packages can be JavaScript shims headed by `#!/usr/bin/env node`; a launchd or
# systemd child has no reliable interactive PATH, so persist those as an
# explicit Node binary plus the shim path as the first argument.
ADAPTER="$(sed -n 's/^command[[:space:]]*=[[:space:]]*"\(.*\)".*$/\1/p' "$CONFIG_FILE" | head -1)"
ADAPTER_OK=1
ADAPTER_RESOLVED=""
case "$ADAPTER" in
  "") : ;; # no adapter line (unusual config) — nothing to check
  /*)
    if [ -x "$ADAPTER" ]; then ADAPTER_RESOLVED="$ADAPTER"; else ADAPTER_OK=0; fi
    ;;
  *)
    ADAPTER_ABS="$(command -v "$ADAPTER" 2>/dev/null || true)"
    if [ -z "$ADAPTER_ABS" ] && [ "$ADAPTER" = "claude-agent-acp" ] && command -v npm >/dev/null 2>&1; then
      info "agent adapter '$ADAPTER' not found — installing @agentclientprotocol/claude-agent-acp (npm -g) …"
      npm install -g @agentclientprotocol/claude-agent-acp >/dev/null 2>&1 || true
      ADAPTER_ABS="$(command -v claude-agent-acp 2>/dev/null || true)"
    fi
    if [ -n "$ADAPTER_ABS" ]; then
      ADAPTER_RESOLVED="$ADAPTER_ABS"
    else
      ADAPTER_OK=0
    fi
    ;;
esac

if [ "$ADAPTER_OK" = "1" ] && [ -n "$ADAPTER_RESOLVED" ]; then
  if [ "$(head -n 1 "$ADAPTER_RESOLVED" 2>/dev/null || true)" = "#!/usr/bin/env node" ]; then
    NODE_BIN="$(command -v node 2>/dev/null || true)"
    if [ -z "$NODE_BIN" ]; then
      ADAPTER_OK=0
      ADAPTER_ERROR="the adapter needs Node.js, but node was not found on PATH"
    else
      python3 - "$CONFIG_FILE" "$NODE_BIN" "$ADAPTER_RESOLVED" <<'PY'
import json, re, sys
path, node, script = sys.argv[1:]
text = open(path).read()
text, count = re.subn(r'(?m)^(\s*)command\s*=\s*"[^"]*"\s*$', lambda m: f'{m.group(1)}command = {json.dumps(node)}', text, count=1)
if count != 1:
    raise SystemExit("could not update adapter.command")
def add_script(match):
    existing = match.group(2).strip()
    values = json.dumps(script)
    return f'{match.group(1)}args = [{values}{", " + existing if existing else ""}]'
text, count = re.subn(r'(?m)^(\s*)args\s*=\s*\[(.*)\]\s*$', add_script, text, count=1)
if count != 1:
    raise SystemExit("could not update adapter.args")
open(path, "w").write(text)
PY
      info "agent adapter: $NODE_BIN $ADAPTER_RESOLVED (explicit Node launcher baked into the config)"
    fi
  else
    sed -i.cheers-bak "s|^command[[:space:]]*=[[:space:]]*\"$ADAPTER\"|command = \"$ADAPTER_RESOLVED\"|" "$CONFIG_FILE" \
      && rm -f "$CONFIG_FILE.cheers-bak"
    info "agent adapter: $ADAPTER_RESOLVED (absolute path baked into the config)"
  fi
fi
if [ "$ADAPTER_OK" = "0" ]; then
  cat >&2 <<EOF

  The agent adapter '$ADAPTER' referenced by the config is not ready${ADAPTER_ERROR:+ ($ADAPTER_ERROR)}, so the
  keep-alive service is NOT being enabled (it would only crash-loop). To finish:
    1. install the adapter, e.g. for Claude:  npm install -g @agentclientprotocol/claude-agent-acp
    2. put its ABSOLUTE path into $CONFIG_FILE (adapter.command), then:
       systemctl --user enable --now cheers-connector-$ACCOUNT_ID.service   # linux
       # (macOS: launchctl load ~/Library/LaunchAgents/com.cheers.connector.$ACCOUNT_ID.plist)
  Config + token are already in place — no new pairing code is needed.
EOF
fi

# ── 5. keep-alive service (default on; skipped while the adapter is missing) ──
START_BY_HAND=1
if [ "${CHEERS_INSTALL_DAEMON:-1}" = "1" ] && [ "$ADAPTER_OK" = "1" ]; then
  OS="$(uname -s)"
  if [ "$OS" = "Darwin" ]; then
    LABEL="com.cheers.connector.$ACCOUNT_ID"
    PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
    mkdir -p "$HOME/Library/LaunchAgents"
    # Optional EnvironmentVariables from the agent credential sidecar.
    ENV_PLIST_XML=""
    if [ -n "${AGENT_ENV_FILE:-}" ] && [ -f "$AGENT_ENV_FILE" ]; then
      ENV_PLIST_XML="$(python3 - "$AGENT_ENV_FILE" <<'PY'
import sys
path = sys.argv[1]
entries = []
for raw in open(path):
    line = raw.strip()
    if not line or line.startswith("#") or "=" not in line:
        continue
    k, _, v = line.partition("=")
    k, v = k.strip(), v.strip()
    if len(v) >= 2 and ((v[0] == v[-1] == '"') or (v[0] == v[-1] == "'")):
        v = v[1:-1]
    def esc(s):
        return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    entries.append(f"    <key>{esc(k)}</key>\n    <string>{esc(v)}</string>")
if entries:
    print("  <key>EnvironmentVariables</key>\n  <dict>")
    print("\n".join(entries))
    print("  </dict>")
PY
)"
    fi
    cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key>
  <array><string>$BIN</string><string>run</string><string>--config</string><string>$CONFIG_FILE</string><string>--name</string><string>$ACCOUNT_ID</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>$CONFIG_DIR/$ACCOUNT_ID.out.log</string>
  <key>StandardErrorPath</key><string>$CONFIG_DIR/$ACCOUNT_ID.err.log</string>
$ENV_PLIST_XML
</dict></plist>
EOF
    # Flag orphaned macOS LaunchAgents whose config file was removed so users
    # don't accumulate silent crash-looping connector units.
    for old_plist in "$HOME/Library/LaunchAgents"/com.cheers.connector.*.plist; do
      [ -f "$old_plist" ] || continue
      old_label="$(basename "$old_plist" .plist)"
      old_name="${old_label#com.cheers.connector.}"
      if [ "$old_name" != "$ACCOUNT_ID" ] && [ ! -f "$CONFIG_DIR/cheers-daemon.$old_name.toml" ]; then
        warn "found orphaned LaunchAgent '$old_label' (missing $CONFIG_DIR/cheers-daemon.$old_name.toml); clean up with: launchctl bootout gui/\$(id -u)/$old_label && rm '$old_plist'"
      fi
    done
    launchctl unload "$PLIST" >/dev/null 2>&1 || true
    launchctl load "$PLIST"
    info "installed launchd unit → $PLIST"
    START_BY_HAND=0
  elif command -v systemctl >/dev/null 2>&1; then
    UNIT_DIR="$HOME/.config/systemd/user"
    UNIT="$UNIT_DIR/cheers-connector-$ACCOUNT_ID.service"
    mkdir -p "$UNIT_DIR"
    ENV_FILE_LINE=""
    if [ -n "${AGENT_ENV_FILE:-}" ] && [ -f "$AGENT_ENV_FILE" ]; then
      ENV_FILE_LINE="EnvironmentFile=$AGENT_ENV_FILE"
    fi
    cat > "$UNIT" <<EOF
[Unit]
Description=Cheers ACP connector ($ACCOUNT_ID)
After=network-online.target

[Service]
ExecStart=$BIN run --config $CONFIG_FILE --name $ACCOUNT_ID
Restart=always
RestartSec=2
$ENV_FILE_LINE

[Install]
WantedBy=default.target
EOF
    systemctl --user daemon-reload
    systemctl --user enable --now "cheers-connector-$ACCOUNT_ID.service"
    # enable --now only starts a previously inactive unit; re-running install.sh
    # to rotate ANTHROPIC_API_KEY / EnvironmentFile must restart an already-
    # active process so it picks up the new credential sidecar.
    systemctl --user restart "cheers-connector-$ACCOUNT_ID.service"
    info "installed systemd --user unit → $UNIT"
    START_BY_HAND=0
  else
    info "no launchd/systemd found — falling back to the connector's own daemon"
  fi
fi

# ── 6. fallback start + status ────────────────────────────────────────────────
if [ "$ADAPTER_OK" = "0" ]; then
  # Starting now would only crash — the finish steps were printed above.
  printf '\n\033[1;33m! incomplete.\033[0m bot "%s" (%s) installed but NOT started — install the agent adapter, then start the service.\n' "$ACCOUNT_ID" "$AGENT_TYPE"
  exit 1
fi
if [ "$START_BY_HAND" = "1" ]; then
  # Shell fallback: export credential sidecar so the daemon child inherits them.
  if [ -n "${AGENT_ENV_FILE:-}" ] && [ -f "$AGENT_ENV_FILE" ]; then
    set -a
    # shellcheck disable=SC1090
    . "$AGENT_ENV_FILE"
    set +a
  fi
  "$BIN" start --config "$CONFIG_FILE" --name "$ACCOUNT_ID" || true
fi
sleep 1
"$BIN" status --name "$ACCOUNT_ID" || true

# Verify the gateway behind CONTROL_URL is actually reachable before claiming
# success so a stale CHEERS_CONNECTOR_PUBLIC_BASE (e.g. ws://localhost:8000)
# fails visibly instead of printing a misleading green checkmark.
HEALTH_URL="$(printf '%s' "$CONTROL_URL" | sed -e 's|^wss://|https://|' -e 's|^ws://|http://|' -e 's|/ws/.*$|/health|')"
if curl -fsS --max-time 5 "$HEALTH_URL" >/dev/null 2>&1; then
  printf '\n\033[1;32m✓ done.\033[0m bot "%s" (%s) connecting to %s\n' "$ACCOUNT_ID" "$AGENT_TYPE" "$CONTROL_URL"
else
  printf '\n\033[1;33m! installed, but gateway unreachable.\033[0m could not reach %s (for %s)\n' "$HEALTH_URL" "$CONTROL_URL" >&2
  printf '  Check CHEERS_CONNECTOR_PUBLIC_BASE on the server or edit %s, then restart the service.\n' "$CONFIG_FILE" >&2
fi
if [ "${CHEERS_AUTO_UPDATE:-0}" != "1" ]; then
  info "tip: signed self-update is available — set [update] auto = true in $CONFIG_FILE (connector >= 0.1.27), or re-install with CHEERS_AUTO_UPDATE=1"
fi

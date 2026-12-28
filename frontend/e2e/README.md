# Real browser integration tests

The suite includes focused UI scenarios with mocked service responses and a live
`personal-channels.e2e.ts` scenario against an isolated Gateway and PostgreSQL.
The live scenario uses real authentication, HTTP and WebSockets; it does not
pre-create the ordinary user, Personal workspace or user memberships. Its only
network interception discards the committed POST response and blocks receipt
lookups until reload to simulate connection loss.

`personal-channels.e2e.ts` covers:

1. Register through the actual page, including **Send code** and email verification.
2. Sign out and sign back in through the actual login page. Check both responses
   and the authenticated profile identify the same ordinary `member` user.
3. Select **Personal**, open **New channel**, and submit both **Public** and
   **Private** channels. Check the actual request's workspace and visibility.
4. Reload after each creation, checking the gateway's persisted list and the
   visible, selected channel. Both channels must remain visible at the end.
5. Send through v2 in the Public channel, then reload the persisted message.
6. Send to an authenticated scripted Agent in the Private channel. Discard the
   real committed POST response, reload, recover its real receipt and show the
   finalized Agent reply. Replay the original bytes and require the same receipt.
7. Create a legacy-named artifact through the authenticated WebSocket, rename it
   using the library's view-change action, and open its table from the real gateway.

## Fixture contract

Install frontend dependencies and Chromium, then run the complete fixture from
the repository root with `DATABASE_URL` pointing to a local development Postgres
role that can create databases:

```sh
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend exec playwright install chromium
make test-e2e
```

The fixture creates a fresh checkout-prefixed database, applies migrations, starts
the current source-built Gateway, and assigns frontend and Gateway ports. It
drops only its owned database on completion, including assertion failure. To reuse an
installed local Google Chrome instead of downloading Chromium, run
`E2E_BROWSER_CHANNEL=chrome make test-e2e`.

The owning gateway integration fixture must provision an isolated database and
gateway process, enable open registration, and leave email-provider credentials
unset. The real request-code endpoint generates and hashes the verification code;
the test reads only the new dev-delivery log block for its unique email address.
No verification code is injected or accepted by a test-only API.

Provide these environment variables to Playwright:

| Variable | Required value |
| --- | --- |
| `INTEGRATION_BASE_URL` | An unused `http://127.0.0.1:<port>` for the frontend |
| `E2E_GATEWAY_URL` | The fixture's real HTTP loopback gateway origin, on a different port |
| `E2E_USER_LOGIN` | A fresh, valid username that does not exist yet |
| `E2E_USER_PASSWORD` | A fresh password of at least 12 characters |
| `E2E_USER_EMAIL` | A unique, unregistered email address for this run |
| `CHEERS_E2E_GATEWAY_LOG` | The fixture's private log file; enable the `cheers=info` target |
| `E2E_BROWSER_CHANNEL` | Optional: `chrome` to use locally installed Chrome; unset uses Playwright Chromium |
| `E2E_AGENT_USERNAME` | Unique name for the scripted Agent seeded by the owning Rust fixture |
| `E2E_USER_ID` | Optional expected UUID; otherwise the real registration response supplies it |

The official Playwright `webServer` fixture starts Vite with the gateway proxy
addresses and stops it after the run. It refuses reuse of an existing frontend
process. Both service URLs are restricted to loopback; there is no production
endpoint or shared-account fallback. The gateway fixture owns gateway/DB cleanup.

The gateway integration target `browser_e2e` owns the opt-in test
`ordinary_user_registration_and_personal_channels_in_real_browser`, which starts
the isolated gateway and supplies this environment. It also verifies the final
ordinary-user, Personal owner-membership, and Public/Private channel rows in PG.
It requires two receipts, one accepted Bot/Session/Turn for the private send,
exactly one Bot run after replay, and a completed run with its finalized reply.

`support/browser_agent.rs` seeds only a local Bot, Host, Binding and Bot channel
membership after the browser creates its channel. It authenticates over both real
Agent bridge sockets, accepts the task and commits a deterministic terminal result.
No external model, installed ACP provider or production Agent is invoked; this
validates Gateway/Agent protocol delivery rather than model behavior.

With the fixture environment set and dependencies/browser installed, its browser
command is:

```sh
pnpm --dir frontend exec playwright test --config playwright.config.ts
```

The default Vitest suite does not discover `*.e2e.ts`. A missing browser, service,
registration code, or required environment variable fails this suite; there are no
automatic skips or API-only substitutes.

Failure screenshots and traces are saved in `frontend/test-results`, with the HTML
report in `frontend/playwright-report`. CI retains failure diagnostics for seven
days; these runs use only temporary test accounts. The isolated database is disposed
by its owning fixture rather than deleting channels in the browser teardown,
preserving failed-run evidence for that fixture to inspect.

The companion desktop contract tests run in the normal connector test suite. They consume
`fixtures/desktop-onboarding/gateway-codex.json`, whose contents are verified
against the real gateway renderer, and pass it through the same disk writer as
desktop IPC and the real connector loader. All files are temporary. Regenerate
that fixture explicitly after renderer changes:

```sh
UPDATE_DESKTOP_ONBOARDING_FIXTURE=1 cargo test --manifest-path server/Cargo.toml \
  --locked --features integration --test browser_e2e \
  desktop_onboarding_fixture_matches_gateway_renderer -- --exact
```

`desktop_onboarding_smoke` additionally runs the real connector executable with a
temporary initialize-only ACP fixture and an authenticated loopback bridge. It
checks the runtime's Ready message and correlated configuration acknowledgment,
and verifies that the original malformed `token_file` configuration is rejected.
It never launches an installed agent or connects to a production gateway. The
desktop release workflow runs it against the actual signed bundle sidecar before
publishing assets; `CHEERS_CONNECTOR_SMOKE_BINARY` selects that explicit binary.

## Durable submission browser matrix

The separate `playwright.submissions.config.ts` runs production persistence,
coordination and UI code with intercepted HTTP, without a Gateway or database:

```sh
CHEERS_SUBMISSION_BROWSERS=chromium,firefox,webkit \
  pnpm --dir frontend run test:submissions:browser
```

The default is Chromium. All requested engines must be installed; missing browsers
fail rather than skip. CI requests all three on Linux. Local Chromium and WebKit
checks passed (25 scenarios each). Linux CI also passed all 25 Firefox scenarios. Local macOS Firefox could not
start its profile; macOS Firefox remains unverified. WebKit
coverage does not establish Safari or Tauri WebView acceptance.

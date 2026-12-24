# Connector hosts

Cheers separates the durable channel identity from the machine that runs it:

- `bots` owns channel membership, roles, messages, MCP scopes and approvals.
- `hosts` identifies one ACP connector host and stores only the
  SHA-256 of its `agbi_…` credential.
- Pairing codes are single-use, short-lived and bound to a pending
  `host_id` when minted. Redemption activates that host and
  returns its credential once.

## v1 active/passive rule

A Bot may retain multiple hosts, but a partial unique index permits one
non-revoked active host. Enrolling or explicitly activating another
host demotes the old active host to standby and closes the
Bot's current bridge session. Standby credentials remain device-specific but
cannot authenticate until the owner activates them.

Code execution targets preserve the `host_id` selected at setup time. Activating a different
Host makes the old target unavailable; it does not reinterpret the same checkout on a different
machine. A channel administrator must explicitly bind the new Host and its primary Session
checkout.

## Security invariants

- Agent Bridge accepts host credentials only; a Bot token cannot bypass
  host revocation or active/standby state.
- Credentials are never stored in plaintext and are returned only on redemption
  or rotation.
- Rotation and revocation affect only their host. An active host
  is disconnected immediately; changing a standby host does not disturb
  the active connector.
- Authentication joins the host to its Bot, then all channel/resource
  authorization continues to use the Bot's memberships, roles and approval
  policy. A terminal never expands the Bot's authority.
- Control and data hello frames include the resolved `host_id`; the
  connector rejects a pair whose Bot or host differs.

## Tracking a pairing

Keep the `bot_id` and `host_id` returned by `POST /api/v1/bots/{bot_id}/hosts`.
Read that exact row from the bot's host list. Bot presence alone can describe
the previous device. The gateway reports a host online only when its active,
non-revoked binding matches both live sockets.

| Observation | Action |
|---|---|
| Pending, before `expires_at` | Allow the owner to share the one-time code with the intended device. |
| Pending, expired | Hide the code and offer replacement. |
| Active, offline | Redemption succeeded. Check the connector process and both sockets. |
| Active, online | Offer to open the bot conversation. |
| Standby | Another device is active. Activate this device explicitly to switch. |
| Missing or revoked | Stop using the code and refresh the device list. |
| Read failed | Show a retry state. Never infer success or revoke a host on a failed check. |

Cancelling a pending code and redeeming it serialize on the same pairing row.
If redemption wins, cancellation returns HTTP 409. Refresh the device status.
Never fall back to deleting the host when cancellation fails.

## Management API

- `GET /api/v1/bots/{bot_id}/hosts`
- `POST /api/v1/bots/{bot_id}/hosts/{host_id}/activate`
- `POST /api/v1/bots/{bot_id}/hosts/{host_id}/credential`
- `POST /api/v1/bots/{bot_id}/hosts/{host_id}/reconnect`
- `GET /api/v1/bots/{bot_id}/hosts/{host_id}/repositories`
- `DELETE /api/v1/bots/{bot_id}/hosts/{host_id}/pairing` cancels a pending code.
- `DELETE /api/v1/bots/{bot_id}/hosts/{host_id}` revokes the host itself.

All management endpoints require the Bot owner or a platform administrator.

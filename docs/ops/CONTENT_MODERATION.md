# Content Moderation Operations

This runbook applies to the official public Cheers service. Self-hosted
operators own the equivalent process for their instance.

## Posting controls

All human message writes pass through `domain::messages::create_message`.
Direct bot posts and streamed bot results use the same
`domain::content_moderation` classifier before durable publication. The
built-in rules intentionally cover only high-confidence severe abuse:

- child sexual exploitation material;
- credible direct threats or encouragement of self-harm;
- non-consensual intimate material.

Production operators can add exact instance-specific phrases with
`CONTENT_MODERATION_BLOCKED_TERMS`, separated by commas, semicolons, or
newlines. Do not put personal data, secrets, or an entire reported message in
that variable. Changes require a gateway rebuild/recreate under the repository
migration and deployment rules.

The rejection log contains actor ID, channel ID, time, and policy category. It
must never contain the submitted text or the matching operator phrase. A block
is a prevention decision, not an account sanction; false positives are handled
through support.

## Report response

The public-beta release owner must assign a primary and backup moderator before
opening the TestFlight public link.

1. Check `/settings/reports` and the monitored `tocheers@icloud.com` mailbox
   regularly while the public beta is active, using a review cadence the
   assigned team can sustain. Record that cadence in the release log; do not
   publish a response-time promise the team cannot meet. Set
   `MODERATION_ALERT_EMAIL=tocheers@icloud.com` (alongside `BREVO_API_KEY` and
   `EMAIL_FROM_EMAIL`) so new reports also send a metadata-only email alert
   (report ID, reason, target type/ID, channel ID — never message text) while
   active admins receive an in-app notification and `/settings/reports` badge.
2. Triage imminent harm, child-safety reports, and non-consensual intimate
   material immediately. Preserve only the minimum identifiers required for
   investigation; do not copy prohibited content into email or tickets.
3. Set an accepted report to `reviewing`, investigate channel membership and
   the target message, then record a concise non-sensitive resolution.
4. Remove or restrict prohibited content/accounts using the applicable admin
   controls. Escalate credible imminent danger to the appropriate local
   emergency or child-safety authority; the operator, not the software, makes
   that legal decision.
5. Set the report to `resolved` or `dismissed`. When contact information is
   available, acknowledge the reporter after the report is reviewed; do not
   promise a fixed response time.

Before each public-beta build, test one report, one block, one false-positive
appeal, and one admin resolution using synthetic accounts and content.

## Public-link incident switch

If moderation staffing, the production gateway, or report processing becomes
unavailable, disable the TestFlight Public Link and stop testing the affected
build. Restore distribution only after the queue is current and the reviewer
accounts/core flows pass the smoke test again.

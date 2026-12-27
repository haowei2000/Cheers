# Client navigation and destination ownership

<a name="shared-client-navigation-ia-ios--mac--web"></a>

English · [中文](CLIENT_NAV_IA.zh-CN.md) · [Capability matrix](../product/CAPABILITIES.md) · [Mobile interactions](../../design-system/mobile/INTERACTIONS.md)

**Revised 2026-12-27.** The [Chinese edition](CLIENT_NAV_IA.zh-CN.md) records destination ownership. The names from #355 remain shared. [D-005](decisions/README.md#d-005), [D-019](decisions/README.md#d-019) and [D-040](decisions/README.md#d-040) supersede the former requirements for identical nesting and drawer-first navigation.

## 1. Principles

Give each task a primary home. Secondary entries open that task with the same permissions and outcome. Check [capabilities](../product/CAPABILITIES.md) for availability and fallback. Use [mobile interactions](../../design-system/mobile/INTERACTIONS.md) for state ownership, gestures, Back and recovery.

<a name="2-shell--primary-destinations"></a>
<a name="destinations"></a>

## 2. Shell and primary destinations

[iOS](../../apps/ios/Sources/Views/AppShellView.swift) uses five adaptive destinations. [Android](../../apps/android/app/src/main/java/com/cheers/android/ui/CheersApp.kt) adds entries as the corresponding tasks become available. Web, including PWA, and desktop can use rails, panels and routes.

| Destination | Primary responsibility | Related entry |
|---|---|---|
| Chats | Workspace scope, channel and DM list, conversations | Return from an external target under [D-041](decisions/README.md#d-041). |
| Activity | Personal tasks and history across channels | Open the source for review or action under [D-024](decisions/README.md#d-024). |
| Fleet | Bots, Hosts, pairing and readiness | Direct decisions to Activity and channel associations to Chats. |
| Friends | People, requests and direct conversations | Open a DM in Chats. |
| Settings | Identity, security, preferences and server | Offer supported platform controls. |

### Naming lock

| Canonical (shared) | Do not use as primary label |
| --- | --- |
| **Activity** | “Notifications” alone (invites-only), “Inbox” |
| **Fleet** | “Agents”, “Bots” as the *primary-nav* label |
| **Friends** | “Contacts” |
| **Settings** | “You”, “Profile” as the *primary-nav* label |

### Workspace scope

| Control | Shared behavior |
| --- | --- |
| Workspace switcher | Personal · team workspaces · create/join |
| **All conversations** | Both native clients target a cross-workspace list. Desktop may retain a single selected workspace. |
| **Manage workspace** | Offer a direct entry in the workspace context, such as a header action. Show membership and role tools according to permissions. Refer advanced administration to Web under [D-022](decisions/README.md#d-022). |

## 3. Settings IA (shared sections)

These are task groups. [Web Settings](../../frontend/src/features/settings/SettingsPage.tsx) owns URL sections and account tabs. [iOS Settings](../../apps/ios/Sources/Views/SettingsView.swift) uses grouped sections and sheets. Native clients can organize these tasks independently of Web route IDs.

<a name="31-shared-must-exist-on-ios-and-macweb"></a>

### 3.1 Shared tasks

| Group | Typical entries where supported |
|---|---|
| Profile | Edit display name, status, bio and avatar |
| Account | Password, two-factor authentication, passkeys, linked identities, device sessions, external AI permissions, sign-out and deletion |
| Preferences | Appearance, push status and a link to system settings when required |
| Server | View the current server and switch to another with the correct sign-in flow |
| Legal and support | Privacy, terms, help, account deletion guidance and remote operation safety |

<a name="32-not-a-settings-peer-bots"></a>

### 3.2 Bot management

Fleet owns the catalog, creation and onboarding. A Settings shortcut can open Fleet. Channel settings own membership and permission mode for the Bot in that channel.

<a name="33-desktop--admin-only-intentional-exceptions"></a>

### 3.3 Platform and administrator tools

Tauri can offer local Connector controls, updates and launch at login. Advanced administration, including global members, speech-to-text, runtime settings and safety reports, belongs to authorized Web or desktop surfaces. Remote Host pairing on a phone is a separate task under [D-023](decisions/README.md#d-023).

## 4. Channel-scoped surfaces (shared)

The channel header or tools provide access to members, invitations, settings, files, Artifacts and supported editors. Channel tools manage Session bindings. The composer selects a send target under [D-011](decisions/README.md#d-011).

Open [Stacks directly from the channel](decisions/README.md#d-014). A Stack is a [resource](../product/GLOSSARY.md#resources). Add to Context selects references for a prompt. The [mobile contract](../../design-system/mobile/INTERACTIONS.md) separates direct access from the deferred M17 editing proposal.

## 5. Activity vs Fleet (content contract)

A Bot that needs a decision may appear in Fleet, a chat card and Activity. The personal queue belongs to Activity. Fleet shows readiness and links to the request. The originating domain handles the decision. For notification entry and approval eligibility follow [D-044](decisions/README.md#d-044).

<a name="history-355"></a>

## 6. Convergence checklist (from this IA)

The #355 checklist records the earlier convergence work. Verify each supported build against the [current acceptance criteria](../testing/README.md).

<details>
<summary>Archive · #355 checklist and original completion marks</summary>

1. [x] Rename/merge iOS Notifications → **Activity**; include approvals + invites.
2. [x] Desktop Notification popover (or page) matches Activity sections.
3. [x] Point desktop Settings → Bots at **Fleet**; keep Add bot on Fleet on both.
4. [x] iOS Profile editable (+ display name / status / bio) to match desktop.
5. [x] Desktop Account gains **Devices & sessions** and **External AI permissions**.
6. [x] Unify **Legal & support** link set; add **Server** section semantics on both.
7. [x] Workspace admin gear on iOS drawer header opens Manage workspace (same as desktop sidebar gear).
8. [x] Document exceptions: Connector, About extras, admin sections, optional All conversations.

Remaining polish (not blocking the IA lock):
- [x] iOS avatar upload parity with desktop Profile.
- [x] Desktop Fleet bot detail / token issuance (primary create + manage on Fleet).
- [x] Google identity management on iOS Settings (status + unlink; link via login).

</details>

## 7. Non-goals

This map leaves pixel geometry, tab order and panel nesting to each platform. It makes no claim that every destination is present in every release.

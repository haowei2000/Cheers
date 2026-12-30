# Cheers Frontend Design Guide

> **Language**: English | [中文](DESIGN.zh-CN.md)

The Web implementation guide for the Cheers frontend. The canonical product
design decisions live in `../design-system/DESIGN_LANGUAGE.zh-CN.md`, with the
machine-readable item contract in `../design-system/item-contract.json` and
managed collection behavior in
`../design-system/COLLECTION_MANAGER.zh-CN.md`. Shared components in
`src/components/ui/` implement that contract.

The current product language is **Editorial Correspondence**. If a legacy
recipe later in this file uses a different radius, boxed card, decorative
border, non-standard height, multiline browse item, or neon effect, the
canonical design language wins. Treat that recipe as migration inventory, not
permission to introduce another visual language.

Rules of engagement:

1. If a shared component exists (`Button`, `Input`, `Dialog`, `Avatar`,
   `FloatingPanel`), use it. Don't re-implement its look inline.
2. If none exists, copy the **canonical recipe** below verbatim.
3. If you genuinely need a new pattern, add it here in the same PR.

Button geometry is semantic: `content="icon"` is square at the inherited
ControlSize, `content="text"` owns the 96px slot, and `content="iconText"`
owns the 128px slot. All three use the global `regular` typography token.
Inside `iconText`, the leading icon owns a square ControlSize slot while the
label owns the remaining width and its own horizontal padding. The outer button
must not emulate this with a shared `gap` or a feature-local padding rule.
Text labels align left in every variant and width mode, including fill, selected,
disabled, and loading. Icon+text labels sit next to the icon slot with 4px leading
padding and 12px trailing padding; they never center within the remaining space.
Selectors and disclosures also align their text left. Icon-only controls center
their glyph in the square slot. Ordinary buttons use flat fills without resting
outlines, decorative shadows, or press scaling; focus, selection, and destructive
confirmation keep their semantic indicators.
Visible action labels come from `ActionKey`; object names and context belong in
`aria-label`, adjacent status, or supporting content. Latin labels are limited
to the calibrated 68px label-slot budget (at most eight characters and two words).
This has a zero-exception CI policy: selectors, tabs, menu options, disclosures,
and navigation use their semantic primitives/roles rather than a fabricated action.
`controlWidth="fill"` is allowed for full-width form actions; feature code may
not add another fixed width, horizontal padding, or button typography class.

Existing objects use inline editing. Place an Edit IconButton next to the
object; while editing, replace it in place with Cancel and Save IconButtons.
Do not place a detached Save/Edit text button at the bottom of a section. A
first-time creation form or whole-form submission is the only exception.

Common product actions use `<ActionButton action context>`; feature code does
not choose `content` or `variant`. The registered presentation is:

| Context | Icon only | Text | Icon + text |
|---|---|---|---|
| Window chrome | Back, Close, More, Refresh | — | — |
| Disclosure | Expand, Collapse | — | — |
| Inline edit | Edit, Save, Cancel, Delete, Remove | — | — |
| Full form | — | Back, Cancel | Create, Save |
| Dialog footer | — | Back, Cancel | — |
| Destructive confirmation | — | Cancel | Delete, Remove |
| Account security | — | — | Add, Copy, Turn off, Done, Turn on, Link, Revoke, Set up, Unlink, Update |
| Dark settings | — | Review, Resolve, Dismiss, Test | Check, Turn off, Turn on, Open, Restart, Retry, Save, Sign out, Switch |

Account-security presentation uses one additional tone rule inside the shared
`ActionButton` registry: Add/Done/Turn on/Set up/Update use the dark-surface
emphasis tone; Copy/Link are secondary; Turn off/Revoke/Unlink are danger. Every one
uses the registered utility font, regular type token, icon slot, and visible
label, including disabled and loading states. Button-like external links are
not allowed; render them as underlined semantic links.

Settings pages use the `settings` action context. Its completion actions use
the dark `emphasis` surface instead of the light `primary` surface; supporting
actions use `secondary`, and sign-out/destructive actions use `danger`.

Use `ControlTrigger` for a disclosure whose label/content is the disclosed
object itself (for example a diff file heading). `ActionButton` disclosure is
for a compact standalone chevron in chrome. Icon-only actions must supply an
object-specific `accessibleLabel` when the adjacent context is insufficient.

## Cross-platform item contract

The platform-independent item inventory and information-density contract lives
in `../design-system/item-contract.json`. Web renders that contract through
`PresentationProvider`, `ItemRow`, `ItemChip`, and `IconButton`; SwiftUI and
Compose retain native rendering while using the same anatomy and levels.

`PresentationLevel` is `max | medium | minimal`, with `medium` as the default.
A provider/container supplies the inherited level and an explicit item prop
always wins. Responsive rules may choose the inherited default only. The
levels change information density, never business behavior:

| Level | Visible information |
|---|---|
| `max` | identity, title, full supporting content, preview, state, common actions |
| `medium` | identity, title, inline supporting status, primary/overflow action; browse rows stay single-line |
| `minimal` | minimum identity/title plus every critical state |

Unread, mention, approval, error, and online state must remain perceivable in
all three levels. New semantic entity rows must use `ItemRow` instead of
recreating the leading/title/supporting/status/trailing anatomy in a feature.
Use `ItemGallery` as the canonical visual fixture for the three levels.
`ItemRow.subtitle` is visible at `max` only; a plain-string subtitle remains an
accessible description at `medium`. Current values belong in `status`, and states
that must survive every level belong in `criticalStatus`.

---

## 1. Tokens

### Appearance: system, light, and dark

Cheers supports **System / Light / Dark**, with System as the default. The
preference is stored per device in `cheers.theme`; System listens to
`prefers-color-scheme` live, including changes made while the app is open.
`ThemeProvider` owns state and `index.html` applies the stored preference before
React starts so the initial frame does not flash the wrong appearance.

The Tailwind `zinc`, neutral `indigo`, status, rail, and sidebar palettes resolve
through CSS variables in `index.css`. Existing semantic utility classes therefore
switch globally; product components must not add parallel `dark:` class lists.
Shared controls and custom renderers consume the same tokens. Brand artwork and
isolated sandbox documents may retain their authored colors.

Selection is its own semantic layer: `bg-selected`, `hover:bg-selected-hover`,
`active:bg-selected-active`, and `ring-selected-indicator`. A selected control
combines the neutral fill with a persistent rail, underline, checkmark, or
selected-state inset ring; focus retains the separate two-pixel focus ring.
The recipe lives once in `src/components/ui/selection.ts`:

| Surface | Selected look | Owner |
|---|---|---|
| Button, IconButton, ControlTrigger, ChoiceButton, MenuOption, FileTreeItem | fill + `text-content-strong font-semibold` + inset ring | `selectedClasses("ring")` |
| ItemRow / NavigationItem rows | fill + strong semibold label + left rail | `selectedClasses("rail")` |
| Tabs (`role="tab"` on Button/ControlTrigger, `TabOption`) | transparent + strong semibold label + underline | `tabClasses(selected)` |
| Vertical tab lists (`<Button role="tab" tabOrientation="vertical">` in an `aria-orientation="vertical"` tablist) | same as list rows: fill + strong semibold label + left rail | `tabClasses(selected, "vertical")` |
| Content containers (selected message, canvas node, choice card) | fill + inset ring; body copy keeps its weight | `selectedContainerClasses` |
| Listbox keyboard/pointer highlight (active descendant) | hover fill only, never the selected look | `highlightedClasses` / `MenuOption highlighted` |

Business code passes `selected` (or `highlighted`) to the primitive; it never
re-adds fill, weight, ring, rail, or underline classes, and never overrides the
selected foreground with a resting `text-*` class. `design-system:check`
enforces this with the `localSelectionStyling` rule.
Feature code must not recreate selection with `bg-zinc-*` or translucent
`bg-indigo-*/15` recipes. `prefers-contrast: more` strengthens these shared
tokens without adding another appearance option.

### Four-level neutral foreground hierarchy (non-negotiable)

Every meaningful foreground clears WCAG AA 4.5:1. Web neutral foregrounds use
exactly four semantic levels; `zinc-300/500/600/700` are not foreground colors:

| Level | Token | Use |
|---|---|---|
| Primary | `zinc-50` or `zinc-100` | body copy, headings, ordinary buttons and functional icons |
| Secondary | `zinc-200` | supporting body copy |
| Metadata | `zinc-400` | timestamps, hints, placeholders, section labels and auxiliary notes |
| Disabled | the enabled foreground plus `opacity-50` | every disabled control; never a darker gray token |

`white` and `zinc-950` remain inverse-color exceptions on semantic filled
surfaces. Syntax highlighting may use registered categorical colors. Business
button call sites may not override an ordinary action to `zinc-200/400`.

### Semantic typography aliases

Use semantic text roles when the role is clear; keep raw size tokens for
geometry-driven controls and one-off dense layouts. These classes define the
complete text contract: family, size, line-height, weight/style, and foreground
color.

| Alias | Use |
|---|---|
| `text-message` | Chat messages, markdown copy, long-form previews; defaults to `zinc-200` |
| `text-message-error` | Error text inside a message; italic red serif |
| `text-body` | Ordinary UI body copy; defaults to `zinc-50` |
| `text-body-secondary` | Secondary body copy; defaults to `zinc-200` |
| `text-body-error` / `text-body-warning` | Body-sized state text |
| `text-title` | Small dialog/card titles; semibold `zinc-50` |
| `text-label` | Form labels and compact text actions; defaults to `zinc-400` |
| `text-label-primary` | Compact primary text actions; defaults to `zinc-50` |
| `text-section-label` | Uppercase section dividers and group labels; defaults to `zinc-400` |
| `text-section-label-error` | Uppercase section/error group label |
| `text-caption` | Hints, metadata, descriptions, empty-state copy; defaults to `zinc-400` |
| `text-caption-error` / `text-caption-italic` | Caption-sized state or italic variants |
| `text-metadata` | Minimal-size dense metadata; defaults to `zinc-400` |
| `text-status` | Status values and compact operational figures; defaults to `zinc-50` |

### Color semantics

| Role | Token | Notes |
|---|---|---|
| Accent / interactive | `indigo` | Buttons `indigo-600`, focus rings `indigo-500`, links `indigo-400`; persistent selection uses the separate neutral `selected` layer |
| Danger / error | `red` | Text `red-400`, soft fills `red-950/40` — **never `rose`** for errors |
| Attention / mention | `rose-600` | Mention badges only — the one legitimate rose |
| Success / online | `emerald` | Dots `emerald-500`, text `emerald-400` |
| Warning | `amber-400` | Text at `-400`; soft fills `amber-900/40` |
| Grayscale | `zinc` only | Never `gray`, `slate`, `neutral`, `stone` |
| Categorical (data-coding) | any tinted hue | Badges that encode *identity*, not state — e.g. permission-capability tags (sky/violet), per-bot activity markers, avatar palette, syntax highlighting. Keep them to tinted badges/marks; never use them for interactive chrome, focus rings or buttons. |

### Surfaces (semantic, back to front)

| Layer | Value |
|---|---|
| App background | `bg-zinc-950` |
| Workspace rail | `bg-rail` |
| Sidebar | `bg-sidebar` |
| Cards, dialogs, popovers | `bg-zinc-900` — no border; separation comes from surface contrast + shadow |
| Fields | `bg-zinc-800 ring-1 ring-inset ring-zinc-600` |
| Chips, soft buttons | `bg-zinc-800` (or `/60` for chips) |
| Inset fields inside dialogs | `bg-zinc-950` |
| Hover on soft surfaces | `bg-zinc-700` |

Settings screens compose `<SettingsSection>` and `<SettingsCard>` rather than
repeating card padding, title, description, and action anatomy. Related regions
inside one card use `<SettingsCardSection>`; it owns the directional hairline,
section heading, description, icon, action slot, and vertical rhythm. Compact KPI
summaries use `<MetricCard>` with a registered semantic `tone`; callers do not
pass arbitrary foreground classes. All three live in `src/components/ui/` and
are demonstrated in the Item Gallery.

**Elevation principle — borderless everywhere.** Layers separate by surface
contrast, shadow, and deliberate spacing, never by layout-affecting box outlines: `border
border-*` is banned on buttons, fields, cards, chips and popovers alike. Filled
form fields use a neutral inset ring so their boundary keeps at least 3:1 contrast. Use
vertical and horizontal gaps as the default way to group stacked regions.
Reserve 1px rules only for dense, data-heavy surfaces where adjacent rows must
be scanned as a table; underline *indicators* remain for tabs. Rings appear
as field boundaries and **states**: neutral (`ring-zinc-600`), focus
(`ring-indigo-500`), and error (`ring-red-500`).

### Physical paper stacking & epistolary elements (E-Ink / Paper)

- **Substrates & carbon ink**: Light mode uses warm uncoated bond paper (`#FAF8F4` canvas, `#FFFEFC` panel, `#F3F0E8` rail/substrate); dark mode uses carbon slate stone (`#161719` canvas, `#1E1F23` panel). Foreground copy uses the four-tier carbon ink ladder (`#0F1012` dense carbon ink, `#1C1D20` primary, `#403F3C` secondary, `#686660` muted) exceeding WCAG AAA standards.
- **De-glassification (Solid Paper Stacking)**: Floating windows (`FloatingPanel`), diff headers, and floating action layers rely on physical paper stacking (`.floating-panel-surface`, `.elevation-raised`, `.elevation-overlay`), using opaque paper fills, 1px hairline perimeter rules, and controlled elevation shadows. Translucent glassmorphism (`backdrop-blur`) is avoided across all interactive surfaces.
- **Typewriter cursor**: Active message streaming renders a mechanical typewriter block cursor (`w-2 h-4 bg-content-strong animate-blink`).
- **Seal stamp authorizations**: Bot trace cards and permission requests render sign-off states as uppercase monospace seal stamps (`[✓ Approved]`, `[✕ Denied]`, `[Needs approval]`) using vermilion (`--tone-danger`) and seal wax amber (`--tone-warning`).
- **Dispatch send action**: Primary message dispatch uses solid carbon ink (`bg-content-strong text-content-on-light`) with tactile active scale response.


### Typography

All production text uses exactly four semantic size tokens: `text-minimal`
(10px), `text-compact` (12px), `text-regular` (14px), or
`text-comfortable` (16px). There are no exceptions for mastheads, dense
panels, code, Diff, charts, or empty states. Do not use Tailwind's default
Tailwind's legacy size names, arbitrary pixel utilities, relative `em` sizing, or
literal `fontSize`; use the corresponding CSS variable when an external API
requires an inline value.

Every text property is registered globally: families, optical variants, size,
line height, tracking, weight, foreground hierarchy, and semantic state color.
Use `text-content-strong`, `text-content-primary`, `text-content-secondary`, or
`text-content-muted` for neutral copy. Use `text-accent-*`, `text-danger-*`,
`text-warning-*`, `text-success-*`, `text-info-*`, and `text-removed-*` for
meaningful states; raw palette foregrounds such as `text-zinc-*` and
`text-red-*` are not production typography APIs.

The Web client has four semantic roles: Source Serif 4 plus Source Han Serif
CN `display`, the same pair at text optical sizes and Medium (500) default weight for `reading`, Source Sans 3
`utility`, and the registered system monospace stack as `code`. The default UI face is utility; entity names, navigation,
buttons, status, warnings, and trace labels must not inherit the reading serif.
Commands, paths, identifiers, logs, and diffs use `font-code`; generic
`font-mono` is not a production typography API.
The Chinese serif is loaded on demand and excluded from the PWA app-shell
precache; CJK utility text falls through to the locale-correct platform sans.

| Role | Recipe |
|---|---|
| Page H1 | `text-comfortable font-semibold` |
| Dialog / panel title | `text-regular font-semibold text-content-primary` |
| Body | `text-regular text-content-secondary` |
| Form label | `text-compact font-medium text-content-muted uppercase tracking-label` |
| Section header | `text-compact font-semibold text-content-muted uppercase tracking-section` |
| In-panel group label | `text-minimal uppercase tracking-label text-content-muted` |
| Hint / helper | `text-compact text-content-muted` — this is the muted-text floor; there is no dimmer text tier (see §1 contrast floor) |
| Code / path / ID | `font-code text-compact` |
| Mini scale (dense panels) | `text-compact` / `text-minimal` — floor is 10px |

Sidebar group labels such as Channels, Private, and Direct
Messages use the static header of `<ItemSection>`. They are typographic
dividers, not disclosure buttons: do not add a chevron, collapsed state, or
`aria-expanded`. A create action, when available, remains a separate labeled
`IconButton` in the section action slot.

### Shape & states

- Radius: the shared ordinary Web rectangle radius is 10px for product items,
  controls, fields, cards, and composer surfaces. Nested overlays use the same
  rule concentrically: outer radius = 10px + the actual content inset. Use
  `rounded-sm` for ordinary surfaces and `rounded-concentric` with
  `--concentric-inset` for an overlay; never introduce another fixed radius.
  Supporting browsers enhance both with `corner-shape: squircle`; standard
  `border-radius` is the fallback. `rounded-full` is reserved for avatars,
  presence, unread dots, progress, and platform-native controls whose shape
  carries meaning.
- Separation: resting controls stay free of layout-affecting borders. Form fields use `ring-1 ring-inset ring-zinc-600`; other controls use spacing and surface contrast first. Use hairline rules only for editorial sections or dense rows that must scan as a register.
- Focus: `focus:ring-2 focus:ring-indigo-500` (buttons use `focus-visible:`) — **never** a bare `focus:border-indigo-*` substitute
- Error: `ring-1 ring-red-500/70` on the field — a state ring, not a resting border
- Disabled: `disabled:opacity-50` everywhere
- Transitions: `transition-colors` on every interactive element

---

## 2. Component catalog

### Route pages and asynchronous sections

Settings, Fleet, Friends, Permissions, and Activity use `PageLayout` for their
scroll owner, route header, content width, gutters, and optional `SectionNav`.
Desktop route actions still pass through `RouteChromeHeader`; specialized chat,
file trees, and workbench canvases retain their own layouts.

Use `AsyncContent` to distinguish loading, failure with retry, and loaded content.
A failed request must retain an explicit error; never replace it with an empty
array and display a successful empty state. Activity's page and dialog both use
`ActivityInbox`, including the same invitation actions and membership refresh.

Existing profiles start in read mode. `InlineEditActions` opens the editor and
keeps Save/Cancel next to its title; cancel restores the saved fields and polling
must preserve an active draft. Collection actions replace the affected row with
`CollectionConfirmationItem`. Read-only/revoke-only collections set `showAdd={false}`
without providing a fabricated add handler.

Form dialogs set `dirty` and `busy` when appropriate. The shared dialog guards
chrome, backdrop, and Escape dismissal, keeps input after Cancel, and blocks
closing during submission. Nested detail headers call `useDialogClose` so they
cannot bypass that guard. Explicit form cancellation remains an intentional exit.
The local `/dev/page-structure.html` preview mounts the real route components for
responsive, theme, form, and error-state verification with an isolated API fixture.
Social-policy drafts remain mounted per visited bot while switching sections or
bots; Cancel restores the saved policy. Failed initial loads replace editable
settings with a retry boundary, so missing data cannot be saved as blank defaults.
Task deletion and personal-extension removal use a pending lock and retain their
confirmation after failure. `/dev/extension-manager.html` exercises the real
extension manager with mocked native commands and never removes machine files.

### 2.1 Buttons — always borderless

Use `<ActionButton>` for registered common actions and `<Button>` for all other
semantic actions (`src/components/ui/action-button.tsx` and `button.tsx`). Variants: `primary`
(indigo fill), `secondary` (zinc soft fill), `ghost` (transparent), `danger`
(red text). Physical sizing must resolve through `ControlSize`: compact 28px,
regular 36px, or comfortable 44px. An icon-only button uses the same selected
ControlSize; it does not introduce a separate 32px tier.
Text buttons default to the registered 96px `slot`; use
`controlWidth="fill"` only when the owning container requires a full-width
control. Label length never determines peer-control width. Business call sites
must not add `px-*`, `pl-*`, or `pr-*` to shared controls; horizontal padding
is owned by the primitive or a registered variant.

Toggle and panel-launch controls pass `selected` to `<Button>` or
`<ControlTrigger>`. The primitive owns the selected fill and exposes
`aria-pressed` for toggles; disclosure triggers retain `aria-expanded` instead.
Business call sites must not recreate selected styling with `className`.
Selected text remains at least 4.5:1 through resting, hover, and active states;
the persistent marker remains at least 3:1 against the selected fill in both
appearances.

Business call sites must not add any local `p-*` to shared controls. Icon actions
use `square` plus a registered `ControlSize`; text actions use the primitive's
registered padding. Flex rows and headers that participate in the control rhythm
resolve to 28/36/44px rather than introducing 32/40/48/56px variants. Semantic
icons resolve to 14/16/20px, and identity marks to 20/28/36px, through the shared
size maps. CI rejects each of these violations with a zero ceiling.
Layout spacing uses whole Tailwind spacing steps on the 4px grid; fractional
`0.5/1.5/2.5/3.5` spacing utilities are rejected. Loading indicators consume
`ContentSize` instead of accepting arbitrary numeric sizes.

For contexts the component doesn't fit (dense workbench panels), the soft
recipes are:

| Kind | Recipe |
|---|---|
| Neutral soft | `rounded-lg bg-zinc-800 text-content-secondary hover:bg-zinc-700 hover:text-content-primary` |
| Indigo soft | `rounded-lg bg-indigo-600/15 text-accent-200 hover:bg-indigo-600/30` |
| Danger soft | `rounded-lg bg-red-950/40 text-danger-300 hover:bg-red-950/70` |
| Warning soft | `rounded bg-amber-900/40 text-warning-200 hover:bg-amber-900/60` |

**Don't**: `border border-*` on any button (one exception: the dashed
staged-file chip in `fileView.tsx`, where the dashed outline means "not
fetched yet"). Don't hand-roll `bg-indigo-600` primaries — use `<Button>`.

### 2.2 Leading-icon and search fields

Use `<InputWithLeadingIcon>` for a single-line field with a contextual icon
such as a channel hash. Use `<SearchInput>` for every search or filter field;
it fixes `type="search"`, the Search icon, accessible naming, icon geometry,
and native cancel-button normalization.

```tsx
<InputWithLeadingIcon
  leading={<Hash />}
  aria-label="Channel name"
  placeholder="Channel name…"
/>

<SearchInput
  aria-label="Search workspace members"
  placeholder="Search members…"
/>
```

Both composites render the icon inside the shared `<Input>` boundary. `Input`
alone owns the fill, radius, neutral inset ring, focus ring, error state,
ControlSize, mobile zoom guard, and horizontal padding. Business code must not
wrap an Input in another `focus-within:ring-*` field, manually position a Search
icon, or add `pl-9`; use `containerClassName` only for layout and `className`
only for approved surface/tone overrides.

Use `<Combobox>` when a value set is large enough to require typing and
filtering. It owns `combobox` / `listbox` semantics, active-descendant keyboard
navigation, disabled options, loading, no-results, selection checkmarks, Escape
dismissal, and focus restoration. Keep `<Select>` for short predictable form
choices and `<DropdownSelect>` for compact selectors that do not need filtering.

### 2.3 Text fields

Use `<Input>` for single-line text. Fields are **filled boxes with a neutral
inset boundary** — the fill is the affordance and the ring preserves a 3:1
boundary against adjacent dark surfaces. Focus/error replace that neutral ring. Selects/textareas mirror
the same recipe until a shared component exists:

```tsx
// field canon (input / select / textarea) — no layout-affecting border
className="rounded-lg bg-zinc-800 px-3 py-2 text-regular text-content-primary placeholder:text-content-muted
           ring-1 ring-inset ring-zinc-600
           focus:outline-none focus:ring-2 focus:ring-indigo-500
           disabled:opacity-50"
// error state: add ring-1 ring-red-500/70
```

### 2.4 Overlay surfaces

All overlay surfaces are borderless — the dimmed backdrop (modals) or the
shadow (popovers, windows) provides the separation:

| Surface | Recipe |
|---|---|
| Modal (use `<Dialog>`) | backdrop `bg-black/50`, card `rounded-xl bg-zinc-900 p-4` — no shadow needed |
| Anchored popover (use `<PopoverPanel>` + `usePopoverDismiss`) | `rounded-xl bg-zinc-900 shadow-xl shadow-black/40` |
| Autocomplete / menu list | same as popover, `rounded-lg` acceptable for compact lists |
| Draggable window (use `<FloatingPanel>`) | `rounded-xl bg-zinc-900/95 backdrop-blur-sm shadow-2xl shadow-black/50` |

`shadow-2xl` is reserved for draggable windows; anchored popovers use
`shadow-xl`.

**Anchored popover primitive** (`src/components/ui/popover.tsx`): a `relative`
wrapper holds the trigger and the panel; `usePopoverDismiss(open, onClose,
rootRef)` closes on outside-mousedown / Escape (Escape is claimed with
`preventDefault` so outer Esc handlers skip it); `<PopoverPanel placement="up"|
"down" align="start"|"end">` renders the §2.4 surface at `z-50`. Keep the
trigger inside the root ref so toggling never close-then-reopens:

```tsx
const rootRef = useRef<HTMLDivElement>(null);
usePopoverDismiss(open, close, rootRef);
<div ref={rootRef} className="relative inline-flex">
  <button aria-expanded={open} …>trigger</button>
  {open && <PopoverPanel placement="up" className="w-72 p-1">…</PopoverPanel>}
</div>
```

If the panel must escape a `transform`/`overflow-hidden`/`backdrop-blur`
ancestor, portal to `document.body` instead (ProfileHovercard precedent,
`z-60`).

### 2.5 Chips (composer, files)

Borderless soft pills: `rounded-lg bg-zinc-800/60 px-2 py-1 text-compact`.
Interactive chips add `hover:bg-zinc-800 hover:text-content-secondary`; an active/open
chip passes `selected` to the shared Button or ControlTrigger primitive.

**Composer toolbar controls** (session target, model — the composer card's
controls row) use `<ComposerToolbarButton>`. Both consume the same regular
36px height and 96px width slot; the label is a flexible single line that
truncates inside the slot, so content length never changes the button size.
Use the current bot/model value and a trailing `ChevronDown` that rotates 180°
while open. Closed selectors are quiet; open selectors use the shared selected
surface and marker. A pinned target keeps a visible “Direct · mentions off”
status beside it. Full names and workspace paths remain in accessible names
and tooltips. The group wraps at narrow widths; the primary send action remains
visible. Semantic selection and focus come from the shared `ControlTrigger`
primitive, with mobile touch targets from the regular ControlSize mapping. The composer card itself
is the canonical borderless field with the shared 10px Web radius and
`bg-zinc-800/80` plus
`focus-within:ring-2 focus-within:ring-indigo-500/50` — no resting border.

### 2.6 Badges & counters

Use `<Badge>` for compact, non-interactive status and identity labels. Its
semantic tones are neutral, accent, success, warning, danger, info, and mention;
pass `indicator` when a state needs a redundant dot in addition to its word.
Counts and unread state remain circular through `<UnreadBadge>`. A Badge never
contains an action; removal belongs to the owning Item or chip action slot.

| Badge | Recipe |
|---|---|
| BOT tag | `text-minimal px-1 py-0.5 rounded bg-indigo-900/60 text-accent-300 font-medium` |
| Unread count | `text-minimal font-bold bg-indigo-600 text-content-on-accent rounded-full px-1.5 py-0.5 min-w-[18px] text-center` |
| Mention count | same shape, `bg-rose-600` |
| Role / status label | plain `text-minimal text-content-muted` next to the name (no pill) |

### 2.7 Presence dot

Presence and avatar geometry uses the shared three-tier `ContentSize`: small,
regular, and large. Web mappings are 20/28/36px for avatars, 14/16/20px for
semantic icons, and 6/8/10px for presence dots. Do not override these shared
primitives with local width or height classes. ContentSize is visual content
scale only; its containing control still uses ControlSize for the hit target.

Chat, Discussion, and Reply identity columns use the same regular avatar
inside a regular control that retains a 44px hit target on touch viewports.
Visible timestamps and BOT labels are omitted everywhere. The name has two
registered treatments and no third:

- **Chat** keeps the registered regular 96px identity rail with the sender name
  under the avatar. The rail follows the ContentSize 64/96/128px scale and never
  uses a feature-local width.
- **Discussion** (including threaded replies) renders the avatar alone, as a
  leading slot rather than a rail — a thread is one continuous document read at a
  narrower measure, and repeating the name under every reply spent a rail's width
  restating the avatar. The name moves to the avatar's `title` and `aria-label`,
  so hover and screen readers keep full attribution. A consecutive row indents to
  the avatar's own square, not to 96px.

`MessageItem` takes `identityLayout="rail" | "avatar"`; `MessageList` passes
`"avatar"` on its Discussion render path only. Message-record affordances use the
record icon; raw attachment/trace counts belong in the accessible label and
tooltip, not as unexplained zero-padded folio numbers in the timeline.

Bot progress has one owner: the run overview shows the outcome, tool/error
counts, record disclosure, and adjacent Stop action. Its text wraps so critical
status remains visible on narrow screens. While this overview is present, the
message body renders content without another progress cursor or trace title.
Inline steps show pending approvals first, otherwise the latest tool/event;
pending approvals render their command and direct choices once, without an
additional trace disclosure header. Run lifecycle rows belong only in the
record, and status badges do not repeat as event previews.

`w-2 h-2 rounded-full ring-2 ring-zinc-900` overlaid bottom-right of the
avatar; `bg-emerald-500` online / `bg-zinc-600` offline. One size, one ring
style — don't mix `border` and `ring` variants. (This ring is the avatar
cut-out mask, not a decorative border.)

### 2.8 Tabs — two styles only

- **Underline tabs** are the only tab style. Use `<TabOption>` or pass
  `role="tab"` plus `selected` to `<Button>` / `<ControlTrigger>`; the primitive
  draws the underline (`tabClasses`). Call sites add only layout such as `-mb-px`.
- Segmented single-choice controls are not tabs: use `<ChoiceGroup>`.

Mutually exclusive form choices use `<ChoiceGroup>` and its registered
`<ChoiceButton>` anatomy, not tabs or feature-owned buttons. The group exposes
`radiogroup`/`radio` semantics, one roving tab stop, and arrow/Home/End keyboard
navigation. Each choice uses the shared `iconText` slots at fill width; selected
state uses a neutral filled surface rather than a resting border or an
action-colored treatment.

### 2.9 Empty state

Canon is the Plan panel: centered, icon + primary + secondary line.

```tsx
<div className="flex flex-col items-center justify-center py-8 text-center">
  <SomeIcon className="w-5 h-5 text-content-muted mb-2" />   {/* decorative glyph: zinc-500 ok */}
  <p className="text-compact text-content-muted">Nothing here yet</p>       {/* primary line: meaningful text */}
  <p className="text-compact text-content-muted mt-0.5">It appears when …</p>  {/* secondary line: still meaningful */}
</div>
```

Compact lists may use the one-liner `text-compact text-content-muted py-4 text-center`.

### 2.10 Loading

- Inline / action: `Loader2` icon + `animate-spin`, inheriting `currentColor`.
- Full surface: `Loader2 w-5 h-5 text-content-muted animate-spin` centered.
- Buttons: the built-in `loading` prop of `<Button>`.
- Don't hand-roll CSS border-circle spinners; don't pair a spinner with
  "Loading…" text unless the wait is long.

### 2.11 Close button

`text-content-muted hover:text-content-secondary` with `X w-4 h-4`, top-right. Drawers and
floating panels may add `rounded p-0.5 hover:bg-zinc-800`. Hover target is
`zinc-300` — not `zinc-200`.

### 2.12 List rows

Selectable rows use the shared Item geometry and hover fill. Pass `selected`;
the row draws `selectedClasses("rail")` and NavigationItems expose
`aria-current="page"`. Never suppress the rail with `border-0` (use
`border-b-0` to drop only the divider). Every interactive row needs a hover
state.

Use `<DataTable>` only for genuine two-dimensional data whose columns need a
shared scan order. It owns caption, column scopes, keyboard sorting, loading
skeletons, empty state, alignment, stable sorting, and an optional row-actions
column. Entity and management collections remain `ItemList` / `CollectionManager`;
editable file/YAML tables remain specialized workbench structures.

### 2.13 Field (label + control + hint)

Use `<Field>` (`src/components/ui/field.tsx`) to stack a form label over a
control with an optional hint — the label is **persistent**, never a
placeholder standing in for one (HIG data-entry floor). The label uses the §1
form-label recipe; the control is any shared field (`Input`/`Textarea`/
`Select`) or a custom row (e.g. an emoji box + text input side by side).

```tsx
<Field label="Display name" htmlFor="dn">
  <Input id="dn" value={name} onChange={…} />
</Field>
```

Shared `Input`, `Select`, and `Textarea` inherit the field's accessible label even
through nested layout wrappers. Explicit `aria-label`/`aria-labelledby` values
remain authoritative for composite fields. `htmlFor` links a single control's ID;
give multiple controls distinct names. Visible `status` and `error` text is linked
through `aria-describedby`, and a field error sets `aria-invalid`.

`hint` and `tip` are supplementary help on the label itself. Use `error` for visible
validation failures and `status` for visible current values or required confirmation
instructions. `<HelpLabel>` (`src/components/ui/help-text.tsx`)
uses the existing section title or label as its trigger, with no additional icon or
help button. Standalone notes attach to their corresponding title, field or action.
Settings-card
descriptions and empty-state hints follow this contract. Labels, live status,
errors, irreversible consequences, and screen-reader instructions remain directly
available. Text inside an already-open help panel stays readable in that panel.
Resource enclosure descriptions use the existing info control for hover/focus help
and remain readable inside its expanded Details on touch devices. Keep navigation
links separate from help triggers. Empty states retain a short visible diagnosis;
move optional recovery guidance to that diagnosis, not the status itself. Pairing
expiry, current host identity, granted scopes, and activation consequences remain
visible whenever they affect the next decision.

`<SectionHead>` (same file) is the in-card divider heading —
`text-compact font-semibold text-content-muted uppercase tracking-section`, optional
leading icon. Don't repeat a heading the surrounding chrome already says (a
card whose header shows the identity doesn't also need a "Profile" heading).

### 2.14 Hover help (`<Tip>`)

Supplementary explanation — what a control does, a constraint, a one-time
note, a consequence preview — lives behind `<Tip>`
(`src/components/ui/tip.tsx`), not as a resting paragraph of body copy. The
bubble shows on **hover and keyboard focus** (touch: tap the trigger). It is a
compact inverse surface (`bg-content-strong text-content-on-light`) with `role="tooltip"`,
associated to its trigger via `aria-describedby`. The app-level `TitleTooltip`
applies the same surface to existing native `title` hints without changing the
trigger's layout or hover treatment.

A bubble answers a question, and the pointer only asks one by **coming to rest**:
every hover-opened tip waits out `TOOLTIP_REST_MS` (`src/lib/hoverIntent.ts`) of
stillness on the trigger, and neither a cursor that content arrived under nor one
crossing a toolbar on its way elsewhere opens anything. A press cancels the wait,
so clicking an action control never leaves its tooltip standing open. The existing
text toggles and pins its explanation on click or tap; Escape, blur, or an
outside press dismisses it. Keyboard focus asks
outright and is answered at once. Never start a private `setTimeout` for a tip —
use `whenPointerRests`, so every bubble in the app answers at the same speed.

```tsx
<HelpLabel help="Asks the bot on a schedule and writes the answer back.">Schedule</HelpLabel>
<Tip content={`Current prompt: "${p}". Click to edit.`}>                    {/* wrap any control */}
  <Button size="sm" variant="secondary">Edit prompt</Button>
</Tip>
```

**Never hide behind hover** anything the user must see to act correctly:
validation errors stay inline (`text-danger-400` next to the field), and
irreversible consequences are confirmed in a dialog, not merely tooltipped.
Hover help is for "nice to know", not "need to know".

### 2.15 Danger zone

Destructive actions (delete, disable) sit in their own trailing section
behind a `Danger zone` `<SectionHead>`, divider-separated from the form above
— never inline next to ordinary Save/Add controls. Buttons use the danger
**soft** recipe (`bg-red-950/40 text-danger-300 hover:bg-red-950/70`), never the
accent fill; the irreversible one gets a `…` suffix (`Delete…`) to signal a
confirm step follows (§7 reversibility — prefer a confirm dialog to an
inline red button that fires on first click). Consequences go in a `<Tip>`.

### 2.16 Avatar stack (participant overview)

"Who's here" at a glance — a channel/board's distinct participants as
overlapping avatars, most-relevant first. Used by the Activity ViewBoard
(`ActivityPanel.tsx`'s `ParticipantStrip`).

```tsx
<div className="flex items-center -space-x-2">
  {ids.map((id) => (
    <button
      key={id}
      className={cn(
        "relative rounded-full ring-2 transition-all",
        active ? "ring-indigo-500" : "ring-zinc-900",
        dimmed && "opacity-50 hover:opacity-100"
      )}
    >
      <Avatar size="xs" className="w-6! h-6!" online={m.is_online ?? undefined} … />
    </button>
  ))}
</div>
{overflow > 0 && <span className="ml-1 text-minimal text-content-muted">+{overflow}</span>}
```

The `ring-zinc-900`/`ring-indigo-500` ring doubles as the overlap separator
(resting) and the selected state (active) — don't add a second selection
treatment. Cap the stack (10 is the Activity precedent) and show a plain
`+N`, never render an unbounded row. If the stack drives a filter, clicking
toggles membership in that filter's own selection state — don't invent a
parallel one.

### 2.17 Error notifications — three tiers

Pick the tier by **how much of the user's current work is unusable**, not by
technical severity — and every error names an exit (Retry / Sign in again /
Reload / Go back), never just a statement of failure. Interactive mockup with
live demos of every tier:
[docs/design/ERROR_NOTIFICATIONS.html](../docs/design/ERROR_NOTIFICATIONS.html)
(open in a browser).

| Tier | User state | Form | Component |
|---|---|---|---|
| **S — routine failure** | can keep working | toast, bottom-right, auto-dismisses | `notify.error/warning/success/info` (`src/lib/notify.tsx`) — carries one optional action (`{ label, onClick }`) |
| **M — degraded context** | still readable, but the context is impaired | persistent soft strip atop the affected region; reflects a *state*, unmounts when it clears | `<Banner severity icon action onDismiss>` (`src/components/ui/banner.tsx`) |
| **L — blocked** | must resolve before continuing | blocking dialog · panel/full-page state | `<ErrorDialog action?>` · `<ErrorState icon tone title description action secondaryAction>` (`src/components/ui/error-state.tsx`) |

Global wiring that already exists — extend it, don't rebuild it:

- **Session expiry**: a 401 on any authenticated request (`api/client.ts`
  classifier, `/auth/*` exempt) or a ws `auth_err` flips
  `authStore.sessionExpired` → `App` renders the full-screen **Session
  expired** takeover, whose "Sign in again" round-trips through
  `/login?redirect=…`. Never handle 401 at a call site.
- **Render crashes**: the top-level `ErrorBoundary` (`main.tsx`) renders an
  `ErrorState` with Reload + copy-details. Don't add per-page boundaries
  without a reason.
- **Connection loss**: `useChatRealtime().status` drives the ChannelView
  "Connection lost" `<Banner>` (1.5s grace before showing; auto-clears on
  resubscribe; "Retry now" = `reconnectNow`).

Status → tier quick map: `401` → L takeover (automatic) · route-level
`403`/`404` → `<ErrorState>` in the panel · validation `409`/`422` → inline
field error first (§2.3 error ring + `text-danger-400` line), toast only without
a form · `429`/`5xx`/network → `notify.error` with a Retry action when the
caller can retry · ws drop → M banner. Inline beats toast when the error has
an anchor (a message, a field): keep `MessageItem`-style "Failed to send +
Retry" rows.

**Don't**: `toast.error(String(e))` — it re-degrades the already-humanized
`ApiError` message to `Error: …`; use `notify.error(messageOf(e))`. Don't
hand-roll full-page error markup when `<ErrorState>` fits.

### 2.18 Action icons — semantic convention

One glyph, one action family. A `+`-shaped icon is not a generic "do
something here" mark — it specifically means **create a brand-new resource**.
Attaching, uploading, or adding an *existing* thing each has its own glyph, so
two different actions never share a mark on the same surface (the bug this
codifies: the Workbench file panel once drew *create-file* and *add-to-context*
both as a bare `Plus`).

| Action family | Icon | Applies to |
|---|---|---|
| Create a new resource | `Plus` (bare) | file, folder, session, channel, DM, workspace, permission rule/grant, table row, kanban task |
| Create rooted at a folder | `FolderPlus` | a session rooted at a directory (RemoteWorkspace tree) |
| Attach / upload a file to the message | `Paperclip` | composer "Attach file" (upload / pick channel file), channel files |
| Add a Cheers resource to context | `MessageSquarePlus` | workbench file, ViewBoard, workspace-file reference, suggested-context chip, the composer "Add context" menu — the bundle rides your *next message* |
| Add a selected passage to context | `TextQuote` | a ranged `fs.read` excerpt — a labeled sub-variant of add-to-context (keeps its "quote a passage" meaning) |
| Add a person | `UserPlus` | add friend, invite member (decorative adornments on member-search inputs use it too) |
| `+N` count / overflow | literal `+N` text, **no icon** | avatar-stack overflow, diff added-lines — a quantity, not an action |

Add-to-context is centralized in `AttachContextButton`
(`src/features/chat/context/ContextPickBar.tsx`) — reuse it rather than
hand-drawing an attach glyph. `Paperclip` is reserved: it never means
"add to context" (that pipeline is resource references, not uploaded files).

Pending composer context uses `ItemChip` at regular height. Its remove and
jump actions use compact `IconButton`s inside that registered height; never
wrap a regular action in a padded chip, which creates an unregistered fourth
control height. The pending item and the Add context entry must align to the
same 36px desktop / 44px touch row.


---

## 3. Known gaps (extraction roadmap)

Extracted (were gaps, now shared components): `Select` / `Textarea`
(mirror `Input`), `EmptyState` (§2.9), `Spinner` (§2.10), `Field` +
`SectionHead` (§2.13), `Tip` (§2.14), `SettingsCard` / `SettingsCardSection` /
`SettingsSection`, and
`MetricCard`, `SearchInput`, `Badge`, `Combobox`, and `DataTable`.

The full audit that produced this doc: visual-consistency reports
2026-07-10 (static sweep + live review, see PR #134 context).

---

## 4. Anti-pattern checklist

Reject in review:

- [ ] `gray-*` / `slate-*` / `neutral-*` / `stone-*` anywhere
- [ ] raw palette foregrounds (`text-zinc-*`, `text-red-*`, and peers) instead of semantic text tokens
- [ ] a foreground below the registered `text-content-muted` contrast floor on meaningful copy
- [ ] any interactive element with a hit area below 44×44px (pad the target even when the glyph is smaller)
- [ ] icon-only button without an `aria-label`; `outline-none` without a replacement focus ring; a clickable `<div>` where a `<button>` belongs
- [ ] `rose-*` for errors (rose is mention-only)
- [ ] box borders anywhere — `border border-*` on buttons, fields, cards, chips or popovers (1px `border-b` dividers between regions are fine)
- [ ] hand-rolled `bg-indigo-600` primary buttons
- [ ] `focus:border-*` instead of a focus ring
- [ ] `outline-none` without a replacement focus affordance
- [ ] raw enum / field names in UI copy (`in_progress`, `system_admin`, `bot_id`)
- [ ] new tab / empty-state / spinner styles when §2 already has one
- [ ] `toast.error(String(e))` — use `notify.error(messageOf(e))` (§2.17)
- [ ] hand-rolled error banners / full-page error markup when §2.17 has a tier for it; 401 handling at a call site (the client classifier owns it)
- [ ] `Plus` on anything that isn't "create a brand-new resource" — add-to-context is `MessageSquarePlus`, attach-file is `Paperclip`, add-person is `UserPlus` (§2.18)
- [ ] a new add-to-context affordance drawn with any glyph other than `MessageSquarePlus` (or `TextQuote` for a ranged passage) — or bypassing `AttachContextButton` (§2.18)

### Panel button groups

Panel chrome uses `ButtonGroup` as its layout and surface boundary. Place action
buttons, choice groups, selectors, and switches inside it; each child retains its
own role and state. Floating panel chrome is one non-wrapping row with two islands:
navigation at the left and actions at the right. The right island is measured first;
navigation receives the exact remaining width and adapts within it. Expand/Restore, Dock/Float, and
Close stay fixed; state actions stay visible while secondary actions, including
Minimize, enter More. Do not split groups into percentage slots, wrap action groups,
or let chrome overlap the body. Reserve the measured chrome height above content.

Workbench navigation is `Workbench → Collection → Tab`. Its left island contains the
drag handle, Collection selector/add control, and Tab selector/open control. At the
first measured overflow, add controls move into their corresponding selector menus;
at the next, selectors become icon controls with accessible names and tooltips. Raw
workspace files is a special Collection navigation destination. The right island is
reserved for actions on the current content plus More, Expand/Restore, Dock/Float, and Close. Product
copy says Collection/Tab; persisted `scene_state` and extension `scenes` remain protocol
names and must not be migrated for this presentation change.

### Conversation panel workspace

Channel instruments (ViewBoard, Workbench, remote Workspace, Files) default to a
real right-hand column managed by `PanelWorkspace`. The breakpoint uses the
available **channel** width after navigation: 480px for messages + 320px for the
panel + an 8px separator. Dragging or keyboard-resizing the separator never
reduces either minimum. Width and split preference are remembered per channel.

Multiple instruments use grouped selectors and keep their mounted content when
inactive. Optional vertical split shows the active instrument and another open
instrument; each gets at least 240px, otherwise the workspace returns to tabs.
Float/Dock controls and dragging the panel grip out/back to the right edge offer
explicit floating placement. Only user-floated instruments overlap messages.
Message-specific inspectors remain contextual floating surfaces.

The docked workspace exposes Expand/Restore in the same panel action island. Expand
hides the conversation column and lets the workspace fill the channel content area;
Restore returns to the remembered split width without remounting either content tree.

Below the allocation threshold, Messages/Workspace switches replace overlapping
sheets; both content trees stay mounted. Returning to messages restores composer
focus without scrolling, and timeline reflow preserves the visible message anchor
(or the bottom when following new messages). Explicit open requests activate an
already-open instrument. All controls sit inside ButtonGroup boundaries, and
selectors wrap without truncating groups.

The existing Save/Reset layout controls also apply to the dock workspace.
`.workbench.json` may include `layout.workspace` with column `width` as a channel
fraction, `split`, `ratio`, and `active`. Invalid workspace preferences are ignored
without losing panel visibility declarations. Local changes win until Reset or an
explicit Save; sharing uses the existing version-checked file write. Floating
positions are transient per viewer and never force overlapping windows on peers.

### Host browsing and details

Fleet hosts and a bot's Hosts tab share `HostItem`: a single-line device identity,
Agent/Bot avatar, connection glyph with a short label, and any actionable sign-in
warning. The row is one keyboard-accessible navigation button. It has no nested
lifecycle controls, credential prefix, timestamps, or diagnostic paragraphs.

Opening the row navigates to a Fleet Host detail page with a stable URL. The page
uses `PageLayout` for navigation and refreshes the selected binding through the
existing per-bot hosts API. It exposes version, identifiers, connection and
sign-in history, and available login guidance. Lifecycle actions stay in the
detail view and retain their existing confirmations. Failed reads keep the known
summary visible and offer Refresh; Back returns to the Fleet list or Bot page.

The detail page's Cheers MCP section runs the host's MCP check only on request, through
the registered settings `Check` action with the device name in its accessible
label. Results group by layer (Gateway, Host, Agent) as `MetaRow` lines. Each line
has a status glyph with a spoken verdict, then the finding, its evidence, and the
fix. Verdicts are words, never raw status values. A failed check stays inline, and
the same Check control retries it.

### Management page action proximity

Fleet and Settings share the same centered 5xl page boundary for their inline
header and body. Fleet's Add/Refresh group belongs beside the current section
heading inside the main content column, including desktop window mode; it is not
forwarded to the window titlebar.

Their content columns use `ContentActionScope`. Within this scope, ItemSection
and CollectionManager group collection-level controls next to the heading and
count. Search retains the content width below; Add is rendered exactly once.
Groups may wrap on narrow screens. Item-specific operations remain with their
items, and surfaces outside this scope retain their existing action placement.

### Message resource enclosures

Reply resource cards use `ResourceEnclosure`, a specialized message attachment.
The shared paper surface, structural top rule, and desktop inset distinguish it
from the letter body. This is not a management collection item. The resource
title is a navigation link; preview controls remain outside that link.

Use reading typography for descriptions and document previews, utility typography
for titles and controls. Minimal previews retain the existing Workbench renderer
and interaction dispatcher. Details progressively disclose the full URI, source
version, copy link, and refresh. Preview expands in place. Compact controls retain
the shared 44px touch targets on narrow screens; the desktop inset disappears.

Routine draft loading and successful sync stay quiet. Offline recovery, conflicts,
request results, and remote-execution approval remain visible and actionable.
The local fixture `/dev/enclosures.html` covers documents, A2UI forms, terminal
drafts, TSX, loading failure, and draft conflict at 390/768/1280px in both themes.
Its actions create local previews only and do not execute device commands.

Standard resource actions use the shared `ActionButton` `resourceCard` context:
request (send), copy, open, refresh, and retry are quiet icon buttons, with a
contextual accessible name and tooltip. Info and preview disclosures use square
`ControlTrigger` controls. Keep the authored action description visible beside
the action icon; approval and draft-conflict choices retain explicit text.

### Tailwind 4 build contract

The frontend uses Tailwind 4 through `@tailwindcss/postcss` and loads the shared
TypeScript configuration with `@config` in `src/index.css`. Theme color channels
come from the existing light/dark CSS tokens; do not derive their RGB fallbacks
from Tailwind's default OKLCH palette. Keep `tailwind-merge` on its Tailwind 4
compatible major version.

The browser baseline is Safari 16.4+, Chrome 111+, and Firefox 128+, as documented
in the [Tailwind upgrade guide](https://tailwindcss.com/docs/upgrade-guide).
Validate migrations in the Item Gallery at 390, 768, and 1280px in both themes,
including 200% zoom, named group hover, idle-pointer suppression, and native
checkbox states. Keep the security audit enabled; the Tailwind 3 glob dependency
chain was removed to eliminate the unpatched `braces` advisory.

### Message-send recovery

`SubmissionRecoveryPanel` is a specialized status surface beside the composer, not a browse collection. It inherits ControlSize and preserves critical send/consent states. The shared recovery actions and Dialog own geometry, focus and approval interaction. See the [submission implementation](src/lib/submissions/README.md) for behavior and the `e2e/fixtures/submissionUI.html` browser fixture for status, consent and responsive verification.

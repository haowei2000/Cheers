import { useState, type ReactNode } from "react";
import {
  ArrowRight,
  Bell,
  Check,
  FileText,
  Inbox,
  KeyRound,
  Layers,
  LayoutGrid,
  Plus,
  Reply,
  Settings,
  ShieldCheck,
  Sparkles,
  TextQuote,
  Users,
} from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { ActionTargetChip } from "./action-target-chip";
import { Avatar } from "./avatar";
import { Badge } from "./badge";
import { Banner } from "./banner";
import { Breadcrumb } from "./breadcrumb";
import { Button } from "./button";
import { ButtonGroup } from "./button-group";
import { CheckboxField } from "./checkbox-field";
import { ChoiceGroup } from "./choice-button";
import { CodeBlock } from "./code-block";
import { ConfirmDialog } from "./confirm-dialog";
import { controlHeightClasses, controlIconClasses, ControlSizeProvider, type ControlSize } from "./control-size";
import type { ContentSize } from "./content-size";
import { DataTable, type DataTableColumn } from "./data-table";
import { DateTimeText } from "./date-time-text";
import { Dialog } from "./dialog";
import { Disclosure } from "./disclosure";
import { DropdownSelect } from "./dropdown-select";
import { EditorialIcon } from "@/components/icons/features/editorial-icons";
import { EmptyState } from "./empty-state";
import { ErrorState } from "./error-state";
import { Field } from "./field";
import { FilePathText } from "./file-path-text";
import { FloatPage } from "./float-page";
import { FloatingPanel } from "./floating-panel";
import { HelpLabel } from "./help-text";
import { IconButton } from "./icon-button";
import { InlineEditActions } from "./inline-edit-actions";
import { InlineEditableText } from "./inline-editable-text";
import { InlineReference } from "./inline-reference";
import { Input } from "./input";
import { EntityItem, ItemList, NavigationItem } from "./item";
import { MetricCard } from "./metric-card";
import { CorrespondenceQuote } from "./correspondence-quote";
import { PageLayout, PageSubTabs } from "./page-layout";
import { PresenceDot } from "./presence-dot";
import { ProgressBar } from "./progress-bar";
import { RadioGroup } from "./radio";
import { SearchInput } from "./search-input";
import { SectionNav } from "./section-nav";
import { Select } from "./select";
import { Separator } from "./separator";
import { SettingsSection } from "./settings-card";
import { AutoSaveSection, ExplicitSaveForm } from "./settings-form";
import { Skeleton } from "./skeleton";
import { Spinner } from "./spinner";
import { Stepper } from "./stepper";
import { Switch } from "./switch";
import { TabOption } from "./tab-option";
import { TextLink } from "./text-link";
import { Textarea } from "./textarea";
import { ThemeSelector } from "./theme-selector";
import { UnreadBadge } from "./unread-badge";
import { overlayBackdropClasses, overlaySurfaceClasses } from "./surface";
import { cn } from "@/lib/cn";

type PyramidLayer =
  | "all"
  | "foundations"
  | "primitives"
  | "components"
  | "patterns"
  | "templates"
  | "pages"
  | "application";

interface SampleRow {
  id: string;
  name: string;
  layer: string;
  status: string;
}

const SAMPLE_ROWS: SampleRow[] = [
  { id: "1", name: "Button / Input / Avatar", layer: "Primitives", status: "Ready" },
  { id: "2", name: "Breadcrumb / RadioGroup / Switch", layer: "Components", status: "Ready" },
  { id: "3", name: "SectionNav / SettingsSection", layer: "Patterns", status: "Ready" },
];

const TABLE_COLUMNS: DataTableColumn<SampleRow>[] = [
  { id: "name", header: "Module", cell: (row) => row.name, sortValue: (row) => row.name },
  { id: "layer", header: "Layer", cell: (row) => row.layer, sortValue: (row) => row.layer },
  {
    id: "status",
    header: "Status",
    cell: (row) => <Badge tone="success">{row.status}</Badge>,
    sortValue: (row) => row.status,
  },
];

const LAYER_TABS: ReadonlyArray<{ id: PyramidLayer; label: string }> = [
  { id: "all", label: "All (7)" },
  { id: "foundations", label: "1. Foundations" },
  { id: "primitives", label: "2. Primitives" },
  { id: "components", label: "3. Components" },
  { id: "patterns", label: "4. Patterns" },
  { id: "templates", label: "5. Templates" },
  { id: "pages", label: "6. Pages" },
  { id: "application", label: "7. Application" },
];

function LayerBlock({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle: string;
  children: ReactNode;
}) {
  return (
    <section className="space-y-4 py-6">
      <header className="space-y-1">
        <h2 className="font-display text-comfortable font-semibold text-content-strong">{title}</h2>
        <p className="text-compact text-content-muted">{subtitle}</p>
      </header>
      <Separator />
      <div className="space-y-6">{children}</div>
    </section>
  );
}

/** Interactive 7-layer UI Pyramid gallery for browsing and verifying design-system components. */
export function UiPyramidGallery() {
  const [activeLayer, setActiveLayer] = useState<PyramidLayer>("all");
  const [controlSize, setControlSize] = useState<ControlSize>("regular");
  const [search, setSearch] = useState("");
  const [checked, setChecked] = useState(true);
  const [switched, setSwitched] = useState(true);
  const [radioValue, setRadioValue] = useState<"all" | "mentions" | "none">("mentions");
  const [dropdownValue, setDropdownValue] = useState("components");
  const [componentTab, setComponentTab] = useState<"general" | "members" | "billing">("general");
  const [navSection, setNavSection] = useState<"profile" | "security" | "notifications">("profile");
  const [subTab, setSubTab] = useState<"overview" | "tokens" | "permissions">("overview");
  const [inlineEditing, setInlineEditing] = useState(false);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [floatingOpen, setFloatingOpen] = useState(false);
  const [floatPageOpen, setFloatPageOpen] = useState(false);

  const show = (layer: Exclude<PyramidLayer, "all">) =>
    activeLayer === "all" || activeLayer === layer;
  const contentSize: ContentSize =
    controlSize === "compact" ? "small" : controlSize === "comfortable" ? "large" : "regular";
  const iconClass = controlIconClasses[controlSize];

  return (
    <main className="h-full overflow-y-auto bg-canvas text-content-primary">
      <div className="mx-auto max-w-6xl px-6 py-6 max-md:px-4">
        <header className="flex flex-wrap items-center justify-between gap-4 pb-4">
          <div className="flex items-center gap-3">
            <Layers className="h-5 w-5 text-accent-400" aria-hidden="true" />
            <div>
              <h1 className="font-display text-comfortable font-semibold text-content-strong">
                UI Pyramid Gallery / UI 金字塔预览
              </h1>
              <p className="text-compact text-content-muted">
                Foundations → Primitives → Components → Patterns → Templates → Pages → Application
              </p>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <ControlSizeProvider size="compact">
              <ChoiceGroup
                ariaLabel="Control size"
                value={controlSize}
                onChange={setControlSize}
                options={[
                  { value: "compact", label: "Compact", leading: <LayoutGrid /> },
                  { value: "regular", label: "Regular", leading: <LayoutGrid /> },
                  { value: "comfortable", label: "Comfortable", leading: <LayoutGrid /> },
                ]}
              />
              <ThemeSelector showStatus={false} />
            </ControlSizeProvider>
          </div>
        </header>

        <div role="tablist" aria-label="UI Pyramid layers" className="flex flex-wrap gap-1 border-b border-control/80 pb-2">
          {LAYER_TABS.map((tab) => (
            <TabOption
              key={tab.id}
              label={tab.label}
              selected={activeLayer === tab.id}
              onClick={() => setActiveLayer(tab.id)}
              controlSize="compact"
            />
          ))}
        </div>

        <ControlSizeProvider size={controlSize}>
          {show("foundations") && (
            <LayerBlock
              title="1. Foundations · 设计基础层"
              subtitle="Design Tokens：颜色语义、四级字号（10/12/14/16px）、4px 间距网格、圆角与 ControlSize 节奏。"
            >
              <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <div className="rounded-sm bg-panel p-4 space-y-2">
                  <p className="text-compact font-medium text-content-secondary">Surface &amp; Accent</p>
                  <div className="flex flex-wrap gap-2">
                    <span className="h-7 w-7 rounded-sm bg-canvas ring-1 ring-inset ring-zinc-700" title="bg-canvas" />
                    <span className="h-7 w-7 rounded-sm bg-panel ring-1 ring-inset ring-zinc-700" title="bg-panel" />
                    <span className="h-7 w-7 rounded-sm bg-control ring-1 ring-inset ring-zinc-700" title="bg-control" />
                    <span className="h-7 w-7 rounded-sm bg-accent-500" title="bg-accent-500" />
                  </div>
                </div>
                <div className="rounded-sm bg-panel p-4 space-y-1 sm:col-span-2 lg:col-span-3">
                  <p className="text-compact font-medium text-content-secondary">Typography Scale (10 / 12 / 14 / 16px)</p>
                  <div className="flex flex-wrap items-baseline gap-4">
                    <span className="text-minimal text-content-muted">minimal 10px</span>
                    <span className="text-compact text-content-secondary">compact 12px</span>
                    <span className="text-regular text-content-primary">regular 14px</span>
                    <span className="text-comfortable font-display text-content-strong">comfortable 16px</span>
                  </div>
                </div>
                <div className="rounded-sm bg-panel p-4 space-y-2 sm:col-span-2">
                  <p className="text-compact font-medium text-content-secondary">Font Families · 字体家族</p>
                  <div className="space-y-1">
                    <p className="font-display text-regular text-content-strong">
                      font-display · Source Serif 4 / 思源宋体 — 标题与出版级衬线
                    </p>
                    <p className="font-reading text-regular text-content-primary">
                      font-reading · Editorial Correspondence — 长文阅读与正文衬线
                    </p>
                    <p className="font-utility text-regular text-content-secondary">
                      font-utility · Source Sans 3 — 控件、导航与系统界面无衬线
                    </p>
                    <p className="font-code text-regular text-content-muted">
                      font-code · Monospace — const layer = &quot;foundations&quot;;
                    </p>
                  </div>
                </div>
                <div className="rounded-sm bg-panel p-4 space-y-2 sm:col-span-2">
                  <p className="text-compact font-medium text-content-secondary">Spacing &amp; Radius · 间距与圆角 (4px 网格)</p>
                  <div className="flex flex-wrap items-end gap-4">
                    <div className="space-y-1 text-center">
                      <div className="h-4 w-4 rounded-sm bg-accent-500/40" />
                      <span className="text-minimal text-content-muted">4px</span>
                    </div>
                    <div className="space-y-1 text-center">
                      <div className="h-4 w-8 rounded-sm bg-accent-500/50" />
                      <span className="text-minimal text-content-muted">8px</span>
                    </div>
                    <div className="space-y-1 text-center">
                      <div className="h-4 w-12 rounded-sm bg-accent-500/60" />
                      <span className="text-minimal text-content-muted">12px</span>
                    </div>
                    <div className="space-y-1 text-center">
                      <div className="h-4 w-16 rounded-sm bg-accent-500/70" />
                      <span className="text-minimal text-content-muted">16px</span>
                    </div>
                    <div className="space-y-1 text-center">
                      <div className="h-7 w-7 rounded-sm bg-control ring-1 ring-inset ring-zinc-600" />
                      <span className="text-minimal text-content-muted">rounded-sm</span>
                    </div>
                  </div>
                </div>
                <div className="rounded-sm bg-panel p-4 space-y-2 sm:col-span-2">
                  <p className="text-compact font-medium text-content-secondary">Overlay Material · 浮层材质</p>
                  <div className={cn("relative flex h-24 items-center justify-center overflow-hidden rounded-sm", overlayBackdropClasses)}>
                    <div className={cn("px-4 py-3 text-compact text-content-primary", overlaySurfaceClasses)}>
                      Modal / Popover surface
                    </div>
                  </div>
                  <p className="text-minimal text-content-muted">
                    Shared backdrop opacity and elevation tokens; Dialog and Popover consume the same primitive.
                  </p>
                </div>
              </div>
            </LayerBlock>
          )}

          {show("primitives") && (
            <LayerBlock
              title="2. Primitives · 基础元素层"
              subtitle="Button（变体与三种内容形态）、ActionButton、IconButton、Input、Select、Textarea、Badge、Avatar、PresenceDot、EditorialIcon、Spinner、Skeleton、Separator、HelpLabel、FilePathText、DateTimeText。"
            >
              <div className="space-y-3 rounded-sm bg-panel p-4">
                <p className="text-compact font-medium text-content-secondary">
                  Button Variants (text · 96px) &amp; States
                </p>
                <div className="flex flex-wrap items-center gap-3">
                  <Button action="save" variant="primary" content="text">Primary</Button>
                  <Button action="cancel" variant="secondary" content="text">Secondary</Button>
                  <Button action="refresh" variant="ghost" content="text">Ghost</Button>
                  <Button action="delete" variant="danger" content="text">Danger</Button>
                  <Button action="delete" variant="destructive" content="text">Destructive</Button>
                  <Button action="save" variant="secondary" content="text" disabled>Disabled</Button>
                  <Button action="save" variant="primary" content="text" loading>Loading</Button>
                </div>
                <p className="pt-2 text-compact font-medium text-content-secondary">
                  Button Content Modes (iconText · 128px / icon · square)
                </p>
                <div className="flex flex-wrap items-center gap-3">
                  <Button action="create" variant="primary" content="iconText" label="Create item">
                    <Plus aria-hidden="true" />
                  </Button>
                  <Button action="add" variant="secondary" content="iconText" label="Add entry">
                    <Plus aria-hidden="true" />
                  </Button>
                  <ActionButton action="add" context="toolbar" accessibleLabel="Add item" />
                  <IconButton label="Notifications">
                    <Bell className={iconClass} aria-hidden="true" />
                  </IconButton>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-3">
                <Badge tone="accent">Beta</Badge>
                <Badge tone="success">Healthy</Badge>
                <UnreadBadge contentSize={contentSize}>3</UnreadBadge>
                <Avatar name="Alice Lin" size={contentSize} />
                <PresenceDot contentSize={contentSize} className="bg-emerald-500" />
                <EditorialIcon name="correspondence" contentSize={contentSize} />
                <Spinner contentSize={contentSize} />
                <HelpLabel help="Tooltip & accessible help label">HelpLabel</HelpLabel>
                <InlineReference reference="src/ui/radio.tsx" />
                <TextLink href="#text-link" externalIcon>TextLink</TextLink>
              </div>
              <div className="grid gap-4 sm:grid-cols-2">
                <Input placeholder="Primitive Input..." />
                <Select aria-label="Primitive Select" defaultValue="regular">
                  <option value="compact">Compact</option>
                  <option value="regular">Regular</option>
                  <option value="comfortable">Comfortable</option>
                </Select>
              </div>
              <Textarea rows={2} placeholder="Primitive Textarea..." />
              <div className="grid gap-4 sm:grid-cols-2 items-center">
                <ProgressBar value={64} label="Upload progress" />
                <Skeleton className={`${controlHeightClasses[controlSize]} w-full`} />
              </div>
              <div className="grid gap-4 md:grid-cols-2">
                <div className="min-w-0 space-y-2 rounded-sm bg-panel p-4">
                  <p className="text-compact font-medium text-content-secondary">FilePathText · truncated / wrapped</p>
                  <FilePathText value="/Users/example/Projects/AgentNexus/GrantNexus.optim-sql/packages/connector/src/session.rs" />
                  <FilePathText value="/Users/example/Projects/AgentNexus/GrantNexus.optim-sql/packages/connector/src/session.rs" wrap />
                </div>
                <div className="min-w-0 space-y-2 rounded-sm bg-panel p-4">
                  <p className="text-compact font-medium text-content-secondary">DateTimeText · local / invalid</p>
                  <DateTimeText value="2026-12-23T06:04:30Z" />
                  <DateTimeText value="invalid" />
                </div>
              </div>
              <Separator />
            </LayerBlock>
          )}

          {show("components") && (
            <LayerBlock
              title="3. Components · 组件层"
              subtitle="Field、SearchInput、CheckboxField、RadioGroup、Switch、Breadcrumb、TabOption、NavigationItem、DropdownSelect、ButtonGroup、InlineEditActions、DataTable、Dialog、ConfirmDialog。"
            >
              <div className="space-y-4">
                <Breadcrumb
                  items={[
                    { label: "Workspace", href: "#workspace" },
                    { label: "Settings", onClick: () => setNavSection("profile") },
                    { label: "UI Pyramid" },
                  ]}
                />
                <div className="grid gap-4 md:grid-cols-2">
                  <div className="rounded-sm bg-panel p-4 space-y-2">
                    <p className="text-compact font-medium text-content-secondary">TabOption (Horizontal Tabs)</p>
                    <div role="tablist" aria-label="Component tabs" className="flex items-center gap-1 border-b border-control/80">
                      <TabOption
                        label="General"
                        leading={<Settings className={iconClass} aria-hidden="true" />}
                        selected={componentTab === "general"}
                        onClick={() => setComponentTab("general")}
                      />
                      <TabOption
                        label="Members"
                        leading={<Users className={iconClass} aria-hidden="true" />}
                        selected={componentTab === "members"}
                        onClick={() => setComponentTab("members")}
                      />
                      <TabOption
                        label="Alerts"
                        leading={<Bell className={iconClass} aria-hidden="true" />}
                        selected={componentTab === "billing"}
                        disabled
                        onClick={() => setComponentTab("billing")}
                      />
                    </div>
                  </div>
                  <div className="rounded-sm bg-panel p-4 space-y-2">
                    <p className="text-compact font-medium text-content-secondary">NavigationItem (Vertical Nav Row)</p>
                    <ItemList presentationLevel="minimal" controlSize={controlSize} className="flex flex-col">
                      <NavigationItem
                        title="General"
                        leading={<Settings className={iconClass} aria-hidden="true" />}
                        selected={componentTab === "general"}
                        onClick={() => setComponentTab("general")}
                      />
                      <NavigationItem
                        title="Members"
                        leading={<Users className={iconClass} aria-hidden="true" />}
                        selected={componentTab === "members"}
                        onClick={() => setComponentTab("members")}
                      />
                    </ItemList>
                  </div>
                </div>
                <div className="rounded-sm bg-panel p-4 space-y-2">
                  <p className="text-compact font-medium text-content-secondary">
                    ActionTargetChip (Action Icon + Target Text / Icon / Avatar)
                  </p>
                  <div className="flex flex-wrap items-center gap-2">
                    <ActionTargetChip
                      icon={Reply}
                      actionLabel="Replying to System Administrator"
                      targetLeading={<Avatar name="System Administrator" id="u-admin" size="small" />}
                      tone="neutral"
                      onRemove={() => {}}
                      removeLabel="Cancel reply"
                    >
                      System Administrator
                    </ActionTargetChip>
                    <ActionTargetChip
                      icon={ArrowRight}
                      actionLabel="Delegate to Ada"
                      targetLeading={<Avatar name="Ada" id="bot-ada" size="small" />}
                      tone="mention"
                      onClick={() => {}}
                    >
                      Ada
                    </ActionTargetChip>
                    <ActionTargetChip
                      icon={FileText}
                      actionLabel="Attach plan.md"
                      tone="info"
                      onClick={() => {}}
                    >
                      plan.md
                    </ActionTargetChip>
                    <ActionTargetChip
                      icon={TextQuote}
                      actionLabel="Quoted text"
                      tone="success"
                    >
                      Quoted excerpt
                    </ActionTargetChip>
                  </div>
                </div>
                <div className="grid gap-6 md:grid-cols-2">
                  <div className="space-y-4 rounded-sm bg-panel p-4">
                    <Field label="Search components" htmlFor="pyramid-search">
                      <SearchInput
                        id="pyramid-search"
                        aria-label="Search components"
                        value={search}
                        onChange={(e) => setSearch(e.target.value)}
                        placeholder="Filter by name..."
                      />
                    </Field>
                    <CheckboxField
                      label="Enable desktop notifications"
                      hint="Applies when preferences are saved"
                      checked={checked}
                      onChange={(e) => setChecked(e.target.checked)}
                    />
                    <Switch
                      label="Instant read receipts"
                      stateText={switched ? "On" : "Off"}
                      checked={switched}
                      onChange={(e) => setSwitched(e.target.checked)}
                    />
                  </div>
                  <div className="space-y-4 rounded-sm bg-panel p-4">
                    <RadioGroup
                      ariaLabel="Notification mode"
                      value={radioValue}
                      onChange={setRadioValue}
                      options={[
                        { value: "all", label: "All messages" },
                        { value: "mentions", label: "Mentions only", hint: "Recommended for busy channels" },
                        { value: "none", label: "Muted", disabled: true },
                      ]}
                    />
                    <div className="flex flex-wrap items-center gap-3">
                      <DropdownSelect
                        ariaLabel="Target layer"
                        label={dropdownValue}
                        value={dropdownValue}
                        onSelect={setDropdownValue}
                        options={[
                          { value: "primitives", label: "Primitives" },
                          { value: "components", label: "Components" },
                          { value: "patterns", label: "Patterns" },
                        ]}
                      />
                      <ButtonGroup label="Dialog actions">
                        <Button action="open" variant="secondary" content="text" onClick={() => setDialogOpen(true)}>
                          Open Dialog
                        </Button>
                        <Button action="delete" variant="danger" content="text" onClick={() => setConfirmOpen(true)}>
                          Confirm
                        </Button>
                      </ButtonGroup>
                      <InlineEditActions
                        label="Row title"
                        editing={inlineEditing}
                        onEdit={() => setInlineEditing(true)}
                        onSave={() => setInlineEditing(false)}
                        onCancel={() => setInlineEditing(false)}
                      />
                    </div>
                  </div>
                </div>
                <DataTable
                  label="UI Pyramid summary"
                  columns={TABLE_COLUMNS}
                  rows={SAMPLE_ROWS}
                  getRowKey={(row) => row.id}
                />
                <div className="grid gap-4 md:grid-cols-2">
                  <div className="rounded-sm bg-panel p-4 space-y-3">
                    <p className="text-compact font-medium text-content-secondary">Stepper &amp; Disclosure</p>
                    <Stepper steps={["Choose bot", "Connect host", "Verify"]} currentStep={1} />
                    <Disclosure label="Advanced options">
                      <p className="text-compact text-content-muted">
                        Collapsible disclosure panel using ControlTrigger and aria-controls.
                      </p>
                    </Disclosure>
                  </div>
                  <div className="rounded-sm bg-panel p-4 space-y-3">
                    <p className="text-compact font-medium text-content-secondary">CodeBlock</p>
                    <CodeBlock code="make ui-pyramid" copyable copyLabel="Copy make command" />
                  </div>
                </div>
              </div>
              {dialogOpen && (
                <Dialog title="Component Dialog Preview" onClose={() => setDialogOpen(false)}>
                  <p className="text-regular text-content-secondary">
                    Dialog portals to document.body, traps focus, and supports Escape dismissal.
                  </p>
                  <div className="mt-4 flex justify-end gap-2">
                    <Button action="close" variant="primary" content="text" onClick={() => setDialogOpen(false)}>
                      Close
                    </Button>
                  </div>
                </Dialog>
              )}
              {confirmOpen && (
                <ConfirmDialog
                  title="Delete sample item?"
                  confirmAction="delete"
                  onConfirm={() => setConfirmOpen(false)}
                  onClose={() => setConfirmOpen(false)}
                >
                  This action cannot be undone.
                </ConfirmDialog>
              )}
            </LayerBlock>
          )}

          {show("patterns") && (
            <LayerBlock
              title="4. Patterns · 模式层"
              subtitle="SettingsSection、SectionNav、ItemList/EntityItem、Banner、EmptyState、MetricCard。"
            >
              <div className="space-y-4">
                <Banner severity="info" icon={Sparkles}>
                  Patterns compose Primitives and Components into reusable product workflows.
                </Banner>
                <div className="grid gap-4 sm:grid-cols-3">
                  <MetricCard label="Layers" value="7" tone="accent" />
                  <MetricCard label="Visual Debt" value="0" tone="success" />
                  <MetricCard label="Alerts" value="1" tone="warning" />
                </div>
                <CorrespondenceQuote
                  sourceLabel="#editorial"
                  onJumpSource={() => {}}
                  onJumpItem={() => {}}
                  items={[
                    {
                      id: "q1",
                      senderName: "Alice Lin",
                      excerpt: "Keep resting surfaces borderless and reserve reading serif for correspondence.",
                      timestamp: "10:42 AM",
                    },
                    {
                      id: "q2",
                      senderName: "Design Bot",
                      excerpt: "Click the quote block to inspect the full thread without bottom button clutter.",
                      timestamp: "10:44 AM",
                    },
                  ]}
                />
                <div className="rounded-sm bg-panel p-4 space-y-2">
                  <p className="font-utility text-compact text-content-muted">
                    InlineEditableText (hover &amp; click to edit · Esc to cancel · ⌘/Ctrl+Enter to save)
                  </p>
                  <InlineEditableText
                    value="Keep metadata visually distinct with avatars and file icons."
                    label="sample note"
                    onSave={() => {}}
                  />
                </div>
                <div className="flex flex-col gap-6 rounded-sm bg-panel p-4 sm:flex-row">
                  <SectionNav
                    ariaLabel="Pattern nav"
                    selected={navSection}
                    onSelect={setNavSection}
                    items={[
                      { id: "profile", label: "Profile", icon: Users },
                      { id: "security", label: "Security", icon: KeyRound },
                      { id: "notifications", label: "Alerts", icon: Bell, badge: <UnreadBadge>2</UnreadBadge> },
                    ]}
                  />
                  <div className="min-w-0 flex-1 space-y-4">
                    <SettingsSection title="Active Members" icon={ShieldCheck}>
                      <ItemList presentationLevel="medium" controlSize={controlSize}>
                        <EntityItem
                          title="Alice Lin"
                          subtitle="Maintainer · Online"
                          leading={<Avatar name="Alice Lin" size="regular" />}
                          criticalStatus={<Badge tone="success">Owner</Badge>}
                        />
                        <EntityItem
                          title="Design Bot"
                          subtitle="Automated auditor"
                          leading={<Avatar name="Design Bot" size="regular" />}
                          criticalStatus={<Check className="h-4 w-4 text-success-400" aria-hidden="true" />}
                        />
                      </ItemList>
                    </SettingsSection>
                    <div className="grid gap-4 sm:grid-cols-2">
                      <EmptyState icon={Inbox} title="No pending requests" hint="New requests will appear here." />
                      <ErrorState title="Failed to load items" description="Check your network connection." />
                    </div>
                    <div className="grid gap-4 md:grid-cols-2 rounded-sm bg-canvas/40 p-4">
                      <AutoSaveSection title="AutoSaveSection (Default)" saveState="saved" className="border-t-0 pt-0">
                        <Input defaultValue="Instant save on change / blur" aria-label="Auto-save sample" />
                      </AutoSaveSection>
                      <ExplicitSaveForm title="ExplicitSaveForm (High-risk)" dirty onSave={() => {}} onDiscard={() => {}} className="border-t-0 pt-0">
                        <Input defaultValue="Commits only on Save" aria-label="Explicit save sample" />
                      </ExplicitSaveForm>
                    </div>
                  </div>
                </div>
              </div>
            </LayerBlock>
          )}

          {show("templates") && (
            <LayerBlock
              title="5. Templates · 模板层"
              subtitle="PageLayout（左侧一级 SectionNav + 顶部二级 PageSubTabs）、FloatPage（统一浮动页面模板）、FloatingPanel、PublicPageShell、ChatLayout。"
            >
              <div className="flex flex-wrap items-center gap-3">
                <Button action="open" variant="secondary" content="text" onClick={() => setFloatingOpen(true)}>
                  FloatingPanel
                </Button>
                <Button action="open" variant="primary" content="text" onClick={() => setFloatPageOpen(true)}>
                  FloatPage
                </Button>
              </div>
              <div className="overflow-hidden rounded-sm bg-panel">
                <PageLayout
                  title="Two-Level Tab Template (PageLayout)"
                  description="Left SectionNav (1st level) + top PageSubTabs (2nd level) + main content slot"
                  icon={Settings}
                  onBack={() => setActiveLayer("all")}
                  navigation={
                    <SectionNav
                      ariaLabel="Template rail"
                      selected={navSection}
                      onSelect={setNavSection}
                      items={[
                        { id: "profile", label: "General", icon: Settings },
                        { id: "security", label: "Access", icon: KeyRound },
                        { id: "notifications", label: "Alerts", icon: Bell },
                      ]}
                    />
                  }
                  subNavigation={
                    <PageSubTabs
                      ariaLabel="Template secondary tabs"
                      selected={subTab}
                      onSelect={setSubTab}
                      controlSize={controlSize}
                      items={[
                        { id: "overview", label: "Overview" },
                        { id: "tokens", label: "Tokens" },
                        { id: "permissions", label: "Permissions" },
                      ]}
                    />
                  }
                >
                  <div className="rounded-sm bg-control/40 p-4 text-regular text-content-secondary">
                    Active view: <span className="font-medium text-content-primary">{navSection}</span> /{" "}
                    <span className="font-medium text-content-primary">{subTab}</span>
                  </div>
                </PageLayout>
              </div>
              {floatingOpen && (
                <FloatingPanel
                  title="FloatingPanel Template"
                  icon={Layers}
                  storageKey="ui-pyramid-floating-preview"
                  viewport
                  onClose={() => setFloatingOpen(false)}
                  primaryNavigation={{
                    ariaLabel: "Floating sections",
                    items: [
                      { id: "overview", label: "Overview", selected: subTab === "overview", onSelect: () => setSubTab("overview") },
                      { id: "tokens", label: "Tokens", selected: subTab === "tokens", onSelect: () => setSubTab("tokens") },
                      { id: "permissions", label: "Permissions", selected: subTab === "permissions", onSelect: () => setSubTab("permissions") },
                    ],
                  }}
                >
                  <div className="p-4 text-regular text-content-secondary">
                    Non-modal draggable &amp; resizable window template ({subTab}).
                  </div>
                </FloatingPanel>
              )}
              {floatPageOpen && (
                <FloatPage
                  title="FloatPage Template"
                  icon={Settings}
                  onClose={() => setFloatPageOpen(false)}
                  navigation={
                    <SectionNav
                      ariaLabel="FloatPage rail"
                      selected={navSection}
                      onSelect={setNavSection}
                      items={[
                        { id: "profile", label: "General", icon: Settings },
                        { id: "security", label: "Access", icon: KeyRound },
                        { id: "notifications", label: "Alerts", icon: Bell },
                      ]}
                    />
                  }
                  subNavigation={
                    <PageSubTabs
                      ariaLabel="FloatPage secondary tabs"
                      selected={subTab}
                      onSelect={setSubTab}
                      controlSize={controlSize}
                      items={[
                        { id: "overview", label: "Overview" },
                        { id: "tokens", label: "Tokens" },
                        { id: "permissions", label: "Permissions" },
                      ]}
                    />
                  }
                >
                  <div className="rounded-sm bg-control/40 p-4 text-regular text-content-secondary">
                    Unified FloatPage view: <span className="font-medium text-content-primary">{navSection}</span> /{" "}
                    <span className="font-medium text-content-primary">{subTab}</span>
                  </div>
                </FloatPage>
              )}
            </LayerBlock>
          )}

          {show("pages") && (
            <LayerBlock
              title="6. Pages · 页面层"
              subtitle="具体业务路由页面（由 Templates + Patterns 组装，绑定路由参数与后端数据）。"
            >
              <ItemList presentationLevel="medium" controlSize={controlSize}>
                <EntityItem title="LoginPage / RegisterPage" subtitle="/login, /register · PublicPageShell" />
                <EntityItem title="SettingsPage" subtitle="/settings/* · PageLayout + SectionNav + SettingsSection" />
                <EntityItem title="FriendsPage / FleetPage" subtitle="/friends/*, /fleet/* · PageLayout + CollectionManager" />
                <EntityItem title="NotificationsPage / PermissionsPage" subtitle="/activity, /permissions · PageLayout + DataTable" />
              </ItemList>
            </LayerBlock>
          )}

          {show("application") && (
            <LayerBlock
              title="7. Application · 应用层"
              subtitle="完整产品壳：App.tsx、ThemeProvider、QueryClientProvider、BrowserRouter、ErrorBoundary 与全局 Store。"
            >
              <div className="rounded-sm bg-panel p-4 text-regular text-content-secondary space-y-2">
                <p className="text-content-primary font-medium">App Shell Composition</p>
                <p className="text-compact text-content-muted">
                  ErrorBoundary → QueryClientProvider → ThemeProvider → BrowserRouter → Protected/Public Routes → Realtime Transport
                </p>
              </div>
            </LayerBlock>
          )}
        </ControlSizeProvider>
      </div>
    </main>
  );
}

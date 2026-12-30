import { forwardRef } from "react";
import {
  ArrowLeft,
  Ban,
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Ellipsis,
  Eye,
  EyeOff,
  Fingerprint,
  KeyRound,
  Link2,
  LogOut,
  ListFilter,
  MailQuestion,
  Maximize2,
  Minimize2,
  Pencil,
  Pin,
  Plus,
  RefreshCw,
  Save,
  Send,
  Search,
  ShieldCheck,
  ShieldOff,
  ToggleLeft,
  ToggleRight,
  Trash2,
  Upload,
  Unlink,
  X,
  type LucideIcon,
} from "@/components/icons/actions/action-icons";
import { actionLabel, type ActionKey } from "./action-labels";
import { Button, type ButtonContent, type ButtonProps } from "@/components/ui/button";
import { controlIconClasses, useControlSizeContext } from "@/components/ui/control-size";

export type CommonActionContext =
  | "windowChrome"
  | "toolbar"
  | "resourceCard"
  | "disclosure"
  | "inlineEdit"
  | "form"
  | "dialog"
  | "confirmation"
  | "security"
  | "recovery"
  | "settings";

export type CommonActionKey = Extract<
  ActionKey,
  | "back"
  | "block"
  | "add"
  | "attach"
  | "cancel"
  | "check"
  | "changePassword"
  | "close"
  | "collapse"
  | "copy"
  | "create"
  | "delete"
  | "disable"
  | "dismiss"
  | "done"
  | "edit"
  | "enable"
  | "expand"
  | "forgotPassword"
  | "filter"
  | "link"
  | "manageTwoFactor"
  | "more"
  | "open"
  | "pin"
  | "refresh"
  | "request"
  | "resolve"
  | "restart"
  | "retry"
  | "review"
  | "remove"
  | "revoke"
  | "save"
  | "search"
  | "setup"
  | "signOut"
  | "stop"
  | "switch"
  | "test"
  | "unlink"
  | "uninstall"
  | "unpin"
  | "update"
  | "upload"
  | "watch"
>;

type Presentation = {
  content: ButtonContent;
  icon?: LucideIcon;
  /** Registered longer copy for fill-width launchers; compact ActionKey labels stay slot-safe. */
  label?: string;
  variant: NonNullable<ButtonProps["variant"]>;
};

const commonActionPresentations = {
  resourceCard: {
    copy: { content: "icon", icon: Copy, variant: "ghost" },
    open: { content: "icon", icon: ArrowUpRight, variant: "ghost" },
    request: { content: "icon", icon: Send, variant: "ghost" },
    refresh: { content: "icon", icon: RefreshCw, variant: "ghost" },
    retry: { content: "icon", icon: RefreshCw, variant: "ghost" },
  },
  windowChrome: {
    back: { content: "icon", icon: ArrowLeft, variant: "ghost" },
    close: { content: "icon", icon: X, variant: "ghost" },
    more: { content: "icon", icon: Ellipsis, variant: "ghost" },
    refresh: { content: "icon", icon: RefreshCw, variant: "ghost" },
  },
  toolbar: {
    add: { content: "icon", icon: Plus, variant: "ghost" },
    attach: { content: "icon", icon: Link2, variant: "ghost" },
    filter: { content: "icon", icon: ListFilter, variant: "ghost" },
    open: { content: "icon", icon: ArrowUpRight, variant: "ghost" },
    search: { content: "icon", icon: Search, variant: "ghost" },
    collapse: { content: "icon", icon: Minimize2, variant: "ghost" },
    delete: { content: "icon", icon: Trash2, variant: "danger" },
    expand: { content: "icon", icon: Maximize2, variant: "ghost" },
    pin: { content: "icon", icon: Pin, variant: "ghost" },
    remove: { content: "icon", icon: X, variant: "danger" },
    stop: { content: "icon", icon: EyeOff, variant: "ghost" },
    unpin: { content: "icon", icon: X, variant: "danger" },
    upload: { content: "icon", icon: Upload, variant: "ghost" },
    watch: { content: "icon", icon: Eye, variant: "ghost" },
  },
  disclosure: {
    collapse: { content: "icon", icon: ChevronDown, variant: "ghost" },
    expand: { content: "icon", icon: ChevronRight, variant: "ghost" },
  },
  inlineEdit: {
    cancel: { content: "icon", icon: X, variant: "ghost" },
    delete: { content: "icon", icon: Trash2, variant: "danger" },
    edit: { content: "icon", icon: Pencil, variant: "ghost" },
    remove: { content: "icon", icon: X, variant: "danger" },
    save: { content: "icon", icon: Check, variant: "ghost" },
  },
  form: {
    back: { content: "text", variant: "secondary" },
    cancel: { content: "text", variant: "secondary" },
    create: { content: "iconText", icon: Plus, variant: "primary" },
    save: { content: "iconText", icon: Save, variant: "primary" },
  },
  dialog: {
    back: { content: "text", variant: "secondary" },
    cancel: { content: "text", variant: "secondary" },
  },
  confirmation: {
    uninstall: { content: "iconText", icon: Trash2, variant: "danger" },
    block: { content: "iconText", icon: Ban, variant: "danger" },
    cancel: { content: "text", variant: "secondary" },
    delete: { content: "iconText", icon: Trash2, variant: "danger" },
    remove: { content: "iconText", icon: Trash2, variant: "danger" },
    revoke: { content: "iconText", icon: X, variant: "danger" },
    unlink: { content: "iconText", icon: Unlink, variant: "danger" },
  },
  security: {
    add: { content: "iconText", icon: Fingerprint, variant: "primary" },
    changePassword: { content: "iconText", icon: KeyRound, label: "Change password", variant: "secondary" },
    copy: { content: "iconText", icon: Copy, variant: "secondary" },
    disable: { content: "iconText", icon: ShieldOff, variant: "danger" },
    done: { content: "iconText", icon: Check, variant: "primary" },
    enable: { content: "iconText", icon: ShieldCheck, variant: "primary" },
    forgotPassword: { content: "iconText", icon: MailQuestion, label: "Forgot password", variant: "secondary" },
    link: { content: "iconText", icon: Link2, variant: "secondary" },
    manageTwoFactor: { content: "iconText", icon: ShieldCheck, label: "2FA settings", variant: "secondary" },
    request: { content: "iconText", icon: MailQuestion, variant: "primary" },
    revoke: { content: "iconText", icon: X, variant: "danger" },
    setup: { content: "iconText", icon: ShieldCheck, variant: "primary" },
    unlink: { content: "iconText", icon: Unlink, variant: "danger" },
    update: { content: "iconText", icon: KeyRound, variant: "primary" },
  },
  settings: {
    check: { content: "iconText", icon: RefreshCw, variant: "secondary" },
    disable: { content: "iconText", icon: ToggleLeft, variant: "secondary" },
    dismiss: { content: "text", variant: "secondary" },
    enable: { content: "iconText", icon: ToggleRight, variant: "primary" },
    open: { content: "iconText", icon: ArrowUpRight, variant: "secondary" },
    resolve: { content: "text", variant: "primary" },
    restart: { content: "iconText", icon: RefreshCw, variant: "primary" },
    retry: { content: "iconText", icon: RefreshCw, variant: "secondary" },
    review: { content: "text", variant: "secondary" },
    save: { content: "iconText", icon: Save, variant: "primary" },
    signOut: { content: "iconText", icon: LogOut, variant: "danger" },
    switch: { content: "iconText", icon: RefreshCw, variant: "secondary" },
    test: { content: "text", variant: "secondary" },
  },
  recovery: {
    dismiss: { content: "text", variant: "secondary" },
    review: { content: "text", variant: "secondary" },
    check: { content: "iconText", icon: RefreshCw, variant: "secondary" },
    restart: { content: "iconText", icon: RefreshCw, variant: "secondary" },
    retry: { content: "iconText", icon: RefreshCw, variant: "secondary" },
  },
} as const satisfies Record<CommonActionContext, Partial<Record<CommonActionKey, Presentation>>>;

type CommonActionIntent = {
  [C in CommonActionContext]: {
    action: keyof (typeof commonActionPresentations)[C] & CommonActionKey;
    context: C;
  };
}[CommonActionContext];

export type ActionButtonProps = Omit<
  ButtonProps,
  "action" | "children" | "content" | "label"
> & CommonActionIntent & {
  /** Adds object-specific context to icon-only accessible names, e.g. "Save profile". */
  accessibleLabel?: string;
  /** Overrides an icon-only presentation when a responsive parent has room for text. */
  wideLabel?: string;
};

/**
 * Semantic common-action control. Product code declares intent and context;
 * this registry owns icon/text presentation, tone, and the visible action label.
 */
export const ActionButton = forwardRef<HTMLButtonElement, ActionButtonProps>(
  ({ action, context, accessibleLabel, controlSize, type = "button", wideLabel, variant, ...props }, ref) => {
    const presentation = (commonActionPresentations[context] as Partial<Record<CommonActionKey, Presentation>>)[action] as Presentation;
    const { size: inheritedSize, provided: hasInheritedProvider } = useControlSizeContext();
    const resolvedSize = controlSize ?? (
      hasInheritedProvider || (context !== "windowChrome" && context !== "toolbar")
        ? inheritedSize
        : "compact"
    );
    const Icon = presentation.icon;
    const label = accessibleLabel ?? actionLabel(action);
    const visibleLabel = presentation.label ?? wideLabel;
    const icon = Icon ? <Icon className={controlIconClasses[resolvedSize]} aria-hidden="true" /> : null;

    return (
      <Button
        ref={ref}
        type={type}
        action={visibleLabel ? undefined : action}
        label={visibleLabel}
        content={visibleLabel ? "iconText" : presentation.content}
        variant={variant ?? presentation.variant}
        controlSize={resolvedSize}
        {...props}
        aria-label={accessibleLabel ?? props["aria-label"] ?? (presentation.content === "icon" ? label : undefined)}
        title={presentation.content === "icon" ? (props.title ?? label) : props.title}
      >
        {icon}
      </Button>
    );
  },
);
ActionButton.displayName = "ActionButton";

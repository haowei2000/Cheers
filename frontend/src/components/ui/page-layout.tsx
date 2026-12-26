import type { ComponentType, ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { RouteChromeHeader } from "@/features/desktop/RouteChromeHeader";
import { cn } from "@/lib/cn";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Breadcrumb, type BreadcrumbItem } from "./breadcrumb";
import { ButtonGroup } from "./button-group";
import { ControlSizeProvider, type ControlSize } from "./control-size";
import { HelpLabel } from "./help-text";
import { contentIconClasses } from "./content-size";
import { TabOption } from "./tab-option";

export interface PageSubTabItem<Id extends string> {
  id: Id;
  label: ReactNode;
  leading?: ReactNode;
  disabled?: boolean;
}

const PAGE_HEADER_CONTROL_SIZE = "regular" as const;

/**
 * Top-bar second-level tab strip for `PageLayout`'s `subNavigation` slot.
 * Pairs with a left-side `SectionNav` (1st-level navigation) to form a
 * two-level navigation template without duplicating tablist chrome.
 */
export function PageSubTabs<Id extends string>({
  ariaLabel,
  items,
  selected,
  onSelect,
  controlSize = "regular",
  className,
  actions,
}: {
  ariaLabel: string;
  items: readonly PageSubTabItem<Id>[];
  selected: Id;
  onSelect: (id: Id) => void;
  controlSize?: ControlSize;
  className?: string;
  actions?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-center justify-between gap-4">
      <div
        role="tablist"
        aria-label={ariaLabel}
        className={cn("flex min-w-0 items-center gap-1 overflow-x-auto", className)}
      >
        {items.map((item) => (
          <TabOption
            key={item.id}
            label={item.label}
            leading={item.leading}
            selected={item.id === selected}
            disabled={item.disabled}
            controlSize={controlSize}
            className="shrink-0"
            onClick={() => onSelect(item.id)}
          />
        ))}
      </div>
      {actions}
    </div>
  );
}

/** Route pages share one header, navigation boundary, optional second-level tabs, content width and scroll owner. */
export function PageLayout({
  title,
  description,
  icon: Icon,
  actions,
  navigation,
  subNavigation,
  breadcrumb,
  sectionLabel,
  subSectionLabel,
  onRootClick,
  onSectionClick,
  onBack,
  backLabel = "Back to chat",
  children,
}: {
  title: string;
  description?: ReactNode;
  icon: ComponentType<{ className?: string }>;
  actions?: ReactNode;
  navigation?: ReactNode;
  /** Optional top-row second-level tab bar rendered above `<main>` beside `navigation`. */
  subNavigation?: ReactNode;
  /** Optional hierarchical path rendered in the top bar instead of the plain title. */
  breadcrumb?: readonly BreadcrumbItem[];
  /** Current first-level section label; when set, PageLayout derives the header breadcrumb automatically. */
  sectionLabel?: ReactNode;
  /** Current second-level tab label; appended to the derived breadcrumb after `sectionLabel`. */
  subSectionLabel?: ReactNode;
  onRootClick?: () => void;
  onSectionClick?: () => void;
  onBack?: () => void;
  backLabel?: string;
  children: ReactNode;
}) {
  const navigate = useNavigate();
  const resolvedBreadcrumb: readonly BreadcrumbItem[] | undefined =
    breadcrumb && breadcrumb.length > 0
      ? breadcrumb
      : sectionLabel
        ? [
            { id: "root", label: title, onClick: onRootClick },
            {
              id: "section",
              label: sectionLabel,
              ...(subSectionLabel && onSectionClick ? { onClick: onSectionClick } : {}),
            },
            ...(subSectionLabel ? [{ id: "subSection", label: subSectionLabel }] : []),
          ]
        : undefined;
  return (
    <div className="flex h-full flex-col overflow-hidden bg-canvas text-content-primary">
      <div className="sticky top-0 z-10 shrink-0 bg-canvas">
        <RouteChromeHeader actions={actions}>
          <ControlSizeProvider size={PAGE_HEADER_CONTROL_SIZE}>
          <header className="mx-auto flex w-full max-w-5xl items-center gap-4 px-6 py-5 max-md:px-4">
            <ActionButton action="back" context="windowChrome" controlSize={PAGE_HEADER_CONTROL_SIZE} accessibleLabel={backLabel} onClick={onBack ?? (() => navigate("/chat"))} />
            <Icon className={`${contentIconClasses.regular} shrink-0 text-content-primary`} />
            {resolvedBreadcrumb && resolvedBreadcrumb.length > 0 ? (
              <div className="min-w-0 flex-1">
                <h1 className="sr-only">{title}</h1>
                <Breadcrumb items={resolvedBreadcrumb} />
              </div>
            ) : (
              <h1 className="min-w-0 flex-1 font-display text-regular font-semibold text-content-strong">
                <HelpLabel help={description}>{title}</HelpLabel>
              </h1>
            )}
            {actions && <ButtonGroup label={`${title} actions`} className="ms-auto shrink-0">{actions}</ButtonGroup>}
          </header>
          </ControlSizeProvider>
        </RouteChromeHeader>
      </div>
      <div className="mx-auto flex min-h-0 w-full max-w-5xl flex-1 flex-col gap-6 px-6 pt-6 max-md:px-4 max-md:pt-4 max-sm:overflow-y-auto max-sm:overscroll-contain max-sm:pb-[calc(1.5rem+env(safe-area-inset-bottom))] sm:flex-row sm:overflow-hidden">
        {navigation && (
          <div className="shrink-0 sm:h-full sm:overflow-y-auto sm:overscroll-contain sm:pb-6">
            {navigation}
          </div>
        )}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-4">
          {subNavigation && <div className="shrink-0">{subNavigation}</div>}
          <main className="min-h-0 min-w-0 sm:flex-1 sm:overflow-y-auto sm:overscroll-contain sm:pb-6 sm:pe-1">
            {children}
          </main>
        </div>
      </div>
    </div>
  );
}

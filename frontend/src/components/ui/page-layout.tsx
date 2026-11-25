import type { ComponentType, ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { RouteChromeHeader } from "@/features/desktop/RouteChromeHeader";
import { cn } from "@/lib/cn";
import { ActionButton } from "./action-button";
import { ButtonGroup } from "./button-group";
import type { ControlSize } from "./control-size";
import { HelpLabel } from "./help-text";
import { contentIconClasses } from "./content-size";
import { TabOption } from "./tab-option";

export interface PageSubTabItem<Id extends string> {
  id: Id;
  label: ReactNode;
  leading?: ReactNode;
  disabled?: boolean;
}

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
}: {
  ariaLabel: string;
  items: readonly PageSubTabItem<Id>[];
  selected: Id;
  onSelect: (id: Id) => void;
  controlSize?: ControlSize;
  className?: string;
}) {
  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      className={cn("flex items-center gap-1 overflow-x-auto border-b border-control/80", className)}
    >
      {items.map((item) => (
        <TabOption
          key={item.id}
          label={item.label}
          leading={item.leading}
          selected={item.id === selected}
          disabled={item.disabled}
          controlSize={controlSize}
          onClick={() => onSelect(item.id)}
        />
      ))}
    </div>
  );
}

/** Route pages share one header, navigation boundary, optional second-level tabs, content width and scroll owner. */
export function PageLayout({ title, description, icon: Icon, actions, navigation, subNavigation, onBack, children }: {
  title: string;
  description?: ReactNode;
  icon: ComponentType<{ className?: string }>;
  actions?: ReactNode;
  navigation?: ReactNode;
  /** Optional top-row second-level tab bar rendered above `<main>` beside `navigation`. */
  subNavigation?: ReactNode;
  onBack?: () => void;
  children: ReactNode;
}) {
  const navigate = useNavigate();
  return (
    <div className="h-full overflow-y-auto overscroll-contain bg-canvas text-content-primary">
      <RouteChromeHeader actions={actions}>
        <header className="mx-auto flex w-full max-w-5xl items-center gap-4 px-6 py-5 max-md:px-4">
          <ActionButton action="back" context="windowChrome" accessibleLabel="Back to chat" onClick={onBack ?? (() => navigate("/chat"))} />
          <Icon className={`${contentIconClasses.regular} shrink-0 text-content-primary`} />
          <h1 className="min-w-0 flex-1 font-display text-regular font-semibold text-content-strong">
            <HelpLabel help={description}>{title}</HelpLabel>
          </h1>
          {actions && <ButtonGroup label={`${title} actions`} className="ml-auto shrink-0">{actions}</ButtonGroup>}
        </header>
      </RouteChromeHeader>
      <div className="mx-auto flex w-full max-w-5xl flex-col gap-6 p-6 max-md:p-4 max-md:pb-[calc(1.5rem+env(safe-area-inset-bottom))] sm:flex-row">
        {navigation}
        <div className="min-w-0 flex-1 space-y-4">
          {subNavigation}
          <main className="min-w-0">{children}</main>
        </div>
      </div>
    </div>
  );
}

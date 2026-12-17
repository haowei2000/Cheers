import { Fragment, useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Check } from "@/components/icons/actions/action-icons";
import { DropdownIndicator } from "@/components/icons";
import { cn } from "@/lib/cn";
import { ControlTrigger } from "./control-trigger";
import { MenuOption } from "./menu-option";
import { PopoverPanel, usePopoverDismiss } from "./popover";
import type { ControlSize } from "./control-size";

export interface DropdownSelectOption {
  value: string;
  label: ReactNode;
  leading?: ReactNode;
  disabled?: boolean;
  /** Opens a new group above this entry. Choices and commands remain separate
   *  collections so their accessibility roles cannot be confused. */
  separatorBefore?: boolean;
  /** Names the group this entry opens, the way `<optgroup>` labelled a native
   *  select. The header is decorative; the name is folded into the accessible
   *  name of every entry in the group, so a list of bare paths can still say
   *  which ones are session workdirs and which are the connector's own roots. */
  groupLabel?: string;
}

/** Carry each group's name down to the entries under it, so the decorative header
 *  is not the only place the grouping exists. */
export function withGroups(
  options: DropdownSelectOption[]
): Array<{ option: DropdownSelectOption; group?: string }> {
  let group: string | undefined;
  return options.map((option) => {
    if (option.groupLabel) group = option.groupLabel;
    return { option, group };
  });
}

export function DropdownSelect({
  id,
  label,
  leading,
  content = "text",
  active = false,
  value,
  options,
  onSelect,
  actions = [],
  onAction,
  ariaLabel,
  ariaLabelledBy,
  placement = "down",
  align = "start",
  controlSize,
  controlWidth = "fill",
  disabled,
  className,
  menuClassName,
}: {
  id?: string;
  label: ReactNode;
  leading?: ReactNode;
  /** "icon" collapses the trigger to its leading glyph in a square ControlSize box.
   *  The label and chevron move out of the trigger: the value lives in `ariaLabel`
   *  (accessible name + tooltip) and in the menu, which still carries full text.
   *  For a picker whose options are names rather than glyphs, this is the only
   *  icon form available — N sessions cannot map to N distinguishable marks. */
  content?: "text" | "icon";
  /** Non-default selection, drawn as the shared neutral fill. An icon trigger has
   *  no visible label, so without this "All sessions" and "scoped to one bot" look
   *  identical; the fill is the shape backup the contract requires for a state a
   *  color alone would carry. */
  active?: boolean;
  value?: string | null;
  options: DropdownSelectOption[];
  onSelect: (value: string) => void;
  /** Commands that belong beside the choices but do not become selectable
   *  values. When present, the popup uses menu semantics: choices are
   *  menuitemradio entries and commands are ordinary menuitems. */
  actions?: DropdownSelectOption[];
  onAction?: (value: string) => void;
  ariaLabel: string;
  ariaLabelledBy?: string;
  placement?: "up" | "down";
  align?: "start" | "end";
  controlSize?: ControlSize;
  controlWidth?: "slot" | "fill" | "content";
  disabled?: boolean;
  className?: string;
  menuClassName?: string;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popupId = useId();
  const popupRole = actions.length > 0 ? "menu" : "listbox";
  const choiceRole = actions.length > 0 ? "menuitemradio" : "option";
  usePopoverDismiss(open, () => setOpen(false), rootRef);

  useEffect(() => {
    if (!open) return;
    const frame = window.requestAnimationFrame(() => {
      const selected = menuRef.current?.querySelector<HTMLButtonElement>(
        actions.length > 0
          ? "[role='menuitemradio'][aria-checked='true']:not(:disabled)"
          : "[role='option'][aria-selected='true']:not(:disabled)",
      );
      const first = menuRef.current?.querySelector<HTMLButtonElement>("[role]:not([role='separator']):not(:disabled)");
      (selected ?? first)?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [actions.length, open]);

  const close = (restoreFocus = false) => {
    setOpen(false);
    if (restoreFocus) window.requestAnimationFrame(() => triggerRef.current?.focus());
  };

  const onMenuKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      close(true);
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const items = Array.from(menuRef.current?.querySelectorAll<HTMLButtonElement>("[role]:not([role='separator']):not(:disabled)") ?? []);
    if (!items.length) return;
    event.preventDefault();
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : (current + (event.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
    items[next]?.focus();
  };

  const iconOnly = content === "icon";
  const effectiveLeading = leading ?? options.find((o) => o.value === value)?.leading;

  /* eslint-disable jsx-a11y/no-static-element-interactions -- Composite menu/listbox routes keyboard navigation through its focusable popup and option buttons. */
  return (
    <div
      ref={rootRef}
      className={cn(
        "relative inline-flex min-w-0",
        // A square trigger must keep its registered ControlSize box; without this the
        // flex row shrinks it into an unregistered in-between width.
        iconOnly ? "shrink-0" : controlWidth === "fill" && "w-full",
      )}
    >
      <ControlTrigger
        ref={triggerRef}
        id={id}
        controlSize={controlSize}
        controlWidth={iconOnly ? "slot" : controlWidth}
        square={iconOnly}
        selected={open || active}
        disabled={disabled || (options.length === 0 && actions.length === 0)}
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        title={iconOnly ? ariaLabel : undefined}
        aria-haspopup={popupRole}
        aria-controls={open ? popupId : undefined}
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
        onKeyDown={(event) => {
          if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
          event.preventDefault();
          setOpen(true);
        }}
        className={cn(
          "text-content-primary",
          !(open || active) &&
            (iconOnly
              ? "bg-zinc-900 hover:bg-zinc-800"
              : "bg-transparent ring-1 ring-inset ring-transparent hover:bg-control/40 hover:ring-zinc-300/80 dark:hover:ring-zinc-700/80 hover:text-content-strong"),
          iconOnly ? "justify-center" : "justify-start",
          className,
        )}
      >
        {effectiveLeading && <span className="flex shrink-0 items-center">{effectiveLeading}</span>}
        {!iconOnly && (
          <>
            <span className="min-w-0 flex-1 truncate text-left">{label}</span>
            <DropdownIndicator expanded={open} className="text-content-muted" />
          </>
        )}
      </ControlTrigger>
      {open && (
        <PopoverPanel placement={placement} align={align} className={cn("w-56 max-h-72 overflow-y-auto p-1", menuClassName)}>
          {/* The portalled panel's mouse-down listener prevents its children from reaching outside-dismiss logic. */}
          <div ref={menuRef} id={popupId} role={popupRole} tabIndex={-1} aria-label={ariaLabel} onKeyDown={onMenuKeyDown}>
            {withGroups(options).map(({ option, group }) => {
              const selected = option.value === value;
              return (
                <Fragment key={option.value}>
                  {option.separatorBefore && (
                    <div role="separator" className="my-1 h-px bg-control" />
                  )}
                  {option.groupLabel && (
                    <div className="px-2 pb-1 pt-2 text-section-label" aria-hidden="true">
                      {option.groupLabel}
                    </div>
                  )}
                <MenuOption
                  aria-label={
                    group && typeof option.label === "string"
                      ? `${group}: ${option.label}`
                      : undefined
                  }
                  role={choiceRole}
                  aria-selected={choiceRole === "option" ? selected : undefined}
                  aria-checked={choiceRole === "menuitemradio" ? selected : undefined}
                  selected={selected}
                  disabled={option.disabled}
                  controlSize="regular"
                  label={option.label}
                  leading={option.leading}
                  trailing={selected ? <Check className="h-4 w-4" aria-hidden="true" /> : undefined}
                  onClick={() => {
                    onSelect(option.value);
                    close(true);
                  }}
                />
                </Fragment>
              );
            })}
            {actions.length > 0 && options.length > 0 && (
              <div role="separator" className="my-1 h-px bg-zinc-800" />
            )}
            {actions.map((action) => (
              <Fragment key={action.value}>
                {action.separatorBefore && (
                  <div role="separator" className="my-1 h-px bg-zinc-800" />
                )}
                <MenuOption
                  role="menuitem"
                  disabled={action.disabled}
                  controlSize="regular"
                  label={action.label}
                  leading={action.leading}
                  onClick={() => {
                    onAction?.(action.value);
                    close(true);
                  }}
                />
              </Fragment>
            ))}
          </div>
        </PopoverPanel>
      )}
    </div>
  );
  /* eslint-enable jsx-a11y/no-static-element-interactions */
}

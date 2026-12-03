import { Children, forwardRef, isValidElement, useMemo, useState, type ChangeEvent, type ReactElement, type ReactNode, type SelectHTMLAttributes } from "react";
import { cn } from "@/lib/cn";
import { useFieldControl } from "./field-context";
import { controlHeightClasses, controlSquareClasses, useControlSize, type ControlSize } from "./control-size";
import { DropdownSelect, type DropdownSelectOption } from "./dropdown-select";

export interface SelectProps extends SelectHTMLAttributes<HTMLSelectElement> {
  controlSize?: ControlSize;
  controlWidth?: "slot" | "fill" | "icon" | "content";
  variant?: "default" | "plain";
}

function textFromNode(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textFromNode).join("");
  if (isValidElement<{ children?: ReactNode }>(node)) return textFromNode(node.props.children);
  return "";
}

function extractSelectOptions(children: ReactNode): DropdownSelectOption[] {
  const result: DropdownSelectOption[] = [];

  const visit = (node: ReactNode, pendingGroup?: string) => {
    let activeGroup = pendingGroup;
    for (const child of Children.toArray(node)) {
      if (!isValidElement<{ value?: string | number; disabled?: boolean; label?: string; children?: ReactNode }>(child)) continue;
      if (child.type === "optgroup") {
        visit(child.props.children, child.props.label);
        activeGroup = undefined;
        continue;
      }
      if (child.type === "option") {
        const optionLabel = child.props.children ?? child.props.label ?? "";
        const optionValue = child.props.value !== undefined ? String(child.props.value) : textFromNode(optionLabel);
        result.push({
          value: optionValue,
          label: optionLabel,
          disabled: child.props.disabled,
          ...(activeGroup ? { groupLabel: activeGroup } : {}),
        });
        activeGroup = undefined;
        continue;
      }
      if (child.props.children !== undefined) {
        visit(child.props.children, activeGroup);
      }
    }
  };

  visit(children);
  return result;
}

/**
 * Shared select control: single-select renders through `DropdownSelect` so all
 * dropdowns use Cheers' custom `PopoverPanel` rather than OS-native menus.
 * `multiple` preserves native multi-select semantics where required.
 */
export const Select = forwardRef<HTMLSelectElement, SelectProps>(
  ({ controlSize, controlWidth = "fill", variant = "default", className, children, multiple, value, defaultValue, onChange, disabled, ...props }, ref) => {
    const size = useControlSize(controlSize);
    const fieldProps = useFieldControl({ disabled, ...props });
    const options = useMemo(() => (multiple ? [] : extractSelectOptions(children)), [children, multiple]);
    const isControlled = value !== undefined;
    const [uncontrolledValue, setUncontrolledValue] = useState<string>(() => {
      if (defaultValue !== undefined) return String(defaultValue);
      return options.find((opt) => !opt.disabled)?.value ?? options[0]?.value ?? "";
    });

    if (multiple) {
      return (
        <select
          ref={ref}
          multiple
          value={value}
          defaultValue={defaultValue}
          onChange={onChange}
          className={cn(
            "text-comfortable md:text-regular text-content-primary transition-colors duration-150 cursor-pointer",
            variant === "plain"
              ? "bg-transparent ring-0 border-0 rounded-none px-2 focus:bg-control/40 focus:ring-1 focus:ring-content-strong/40"
              : cn(
                  "rounded-sm px-3 bg-control/60 ring-0",
                  "hover:bg-control-hover hover:text-content-strong",
                  "focus:bg-control/60 focus:ring-1 focus:ring-inset focus:ring-content-strong/50 focus:text-content-strong active:bg-control-active",
                ),
            controlWidth === "fill"
              ? "w-full"
              : controlWidth === "icon"
                ? controlSquareClasses[size]
                : controlWidth === "content"
                  ? "w-auto max-w-full"
                  : "w-32 max-w-full",
            controlHeightClasses[size],
            "focus:outline-none",
            "disabled:opacity-50 disabled:cursor-not-allowed",
            "[&>option]:bg-panel [&>option]:text-content-primary",
            className
          )}
          {...fieldProps}
        >
          {children}
        </select>
      );
    }

    const currentValue = isControlled ? String(value) : uncontrolledValue;
    const selectedOption = options.find((opt) => opt.value === currentValue) ?? options[0];
    const ariaLabel =
      (props["aria-label"] as string | undefined) ||
      (typeof selectedOption?.label === "string" ? selectedOption.label : undefined) ||
      "Select option";

    return (
      <DropdownSelect
        id={fieldProps.id as string | undefined}
        value={currentValue}
        label={selectedOption?.label ?? currentValue}
        options={options}
        disabled={Boolean(disabled)}
        ariaLabel={ariaLabel}
        ariaLabelledBy={fieldProps["aria-labelledby"] as string | undefined}
        controlSize={size}
        controlWidth={controlWidth === "icon" ? "content" : controlWidth}
        content={controlWidth === "icon" ? "icon" : "text"}
        className={cn(
          variant === "plain" ? "rounded-none px-2" : "rounded-sm px-3 bg-control/60",
          className
        )}
        onSelect={(nextValue) => {
          if (!isControlled) setUncontrolledValue(nextValue);
          if (onChange) {
            const syntheticEvent = {
              target: { value: nextValue, name: props.name ?? "", id: fieldProps.id ?? "" },
              currentTarget: { value: nextValue, name: props.name ?? "", id: fieldProps.id ?? "" },
            } as unknown as ChangeEvent<HTMLSelectElement>;
            onChange(syntheticEvent);
          }
        }}
      />
    );
  }
);
Select.displayName = "Select";

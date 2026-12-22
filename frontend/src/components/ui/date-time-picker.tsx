import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Calendar, ChevronLeft, ChevronRight, Clock, X } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { Button } from "./button";
import { ControlTrigger } from "./control-trigger";
import type { ControlSize } from "./control-size";
import { DropdownSelect } from "./dropdown-select";
import { IconButton } from "./icon-button";
import { PopoverPanel, usePopoverDismiss } from "./popover";

const MONTHS = [
  "January", "February", "March", "April", "May", "June",
  "July", "August", "September", "October", "November", "December",
];
const SHORT_MONTHS = [
  "Jan", "Feb", "Mar", "Apr", "May", "Jun",
  "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

function parseDate(value?: string | null): Date | null {
  if (!value || !value.trim()) return null;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d;
}

function formatDisplay(date: Date): string {
  return `${SHORT_MONTHS[date.getMonth()]} ${date.getDate()}, ${date.getFullYear()} · ${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
}

function sameDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

function buildCalendarDays(year: number, month: number): Array<{ date: Date; currentMonth: boolean }> {
  const firstOfMonth = new Date(year, month, 1);
  const startOffset = firstOfMonth.getDay();
  const startDate = new Date(year, month, 1 - startOffset);
  const cells: Array<{ date: Date; currentMonth: boolean }> = [];
  for (let i = 0; i < 42; i++) {
    const d = new Date(startDate.getFullYear(), startDate.getMonth(), startDate.getDate() + i);
    cells.push({ date: d, currentMonth: d.getMonth() === month });
  }
  return cells;
}

export interface DateTimePickerProps {
  value?: string | null;
  onChange: (iso: string | null) => void;
  placeholder?: string;
  ariaLabel: string;
  controlSize?: ControlSize;
  disabled?: boolean;
  className?: string;
}

export function DateTimePicker({
  value,
  onChange,
  placeholder = "Set date…",
  ariaLabel,
  controlSize,
  disabled,
  className,
}: DateTimePickerProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const popupId = useId();
  usePopoverDismiss(open, () => setOpen(false), rootRef);

  const selectedDate = useMemo(() => parseDate(value), [value]);
  const today = useMemo(() => new Date(), []);

  const [viewYear, setViewYear] = useState(() => (selectedDate ?? today).getFullYear());
  const [viewMonth, setViewMonth] = useState(() => (selectedDate ?? today).getMonth());
  const [hour, setHour] = useState(() => (selectedDate ?? today).getHours());
  const [minute, setMinute] = useState(() => (selectedDate ?? today).getMinutes());

  useEffect(() => {
    if (!open) return;
    const anchor = selectedDate ?? new Date();
    setViewYear(anchor.getFullYear());
    setViewMonth(anchor.getMonth());
    setHour(anchor.getHours());
    setMinute(anchor.getMinutes());
  }, [open, selectedDate]);

  const days = useMemo(() => buildCalendarDays(viewYear, viewMonth), [viewYear, viewMonth]);

  const emitWithTime = (base: Date, nextHour: number, nextMinute: number) => {
    const next = new Date(
      base.getFullYear(),
      base.getMonth(),
      base.getDate(),
      Math.max(0, Math.min(23, nextHour)),
      Math.max(0, Math.min(59, nextMinute)),
      0,
      0,
    );
    onChange(next.toISOString());
  };

  const shiftMonth = (delta: number) => {
    const next = new Date(viewYear, viewMonth + delta, 1);
    setViewYear(next.getFullYear());
    setViewMonth(next.getMonth());
  };

  return (
    <div ref={rootRef} className={cn("relative inline-flex w-full min-w-0", className)}>
      <ControlTrigger
        type="button"
        controlSize={controlSize}
        controlWidth="fill"
        selected={open}
        disabled={disabled}
        aria-label={ariaLabel}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? popupId : undefined}
        onClick={() => setOpen((cur) => !cur)}
        className={cn(
          "justify-start text-content-primary",
          !open && "bg-control hover:bg-control-hover hover:text-content-strong",
        )}
      >
        <Calendar className="h-3.5 w-3.5 shrink-0 text-content-muted" aria-hidden="true" />
        <span
          className={cn(
            "min-w-0 flex-1 truncate text-left tabular-nums",
            !selectedDate && "text-content-muted",
          )}
        >
          {selectedDate ? formatDisplay(selectedDate) : placeholder}
        </span>
      </ControlTrigger>

      {open && (
        <PopoverPanel
          placement="down"
          align="start"
          className="w-64 p-3"
        >
          <div id={popupId} role="dialog" aria-label={ariaLabel} className="space-y-3">
            <div className="flex items-center justify-between gap-2">
              <IconButton
                label="Previous month"
                controlSize="compact"
                onClick={() => shiftMonth(-1)}
              >
                <ChevronLeft className="h-3.5 w-3.5" />
              </IconButton>
              <span className="font-utility text-compact font-medium text-content-primary">
                {MONTHS[viewMonth]} {viewYear}
              </span>
              <IconButton
                label="Next month"
                controlSize="compact"
                onClick={() => shiftMonth(1)}
              >
                <ChevronRight className="h-3.5 w-3.5" />
              </IconButton>
            </div>

            <div className="grid grid-cols-7 gap-1 text-center">
              <span className="py-1 font-utility text-minimal text-content-muted">Su</span>
              <span className="py-1 font-utility text-minimal text-content-muted">Mo</span>
              <span className="py-1 font-utility text-minimal text-content-muted">Tu</span>
              <span className="py-1 font-utility text-minimal text-content-muted">We</span>
              <span className="py-1 font-utility text-minimal text-content-muted">Th</span>
              <span className="py-1 font-utility text-minimal text-content-muted">Fr</span>
              <span className="py-1 font-utility text-minimal text-content-muted">Sa</span>
              {days.map(({ date, currentMonth }) => {
                const isSelected = selectedDate ? sameDay(date, selectedDate) : false;
                const isToday = sameDay(date, today);
                return (
                  <Button
                    key={date.toISOString()}
                    type="button"
                    variant="ghost"
                    controlSize="compact"
                    selected={isSelected}
                    className={cn(
                      "px-0 tabular-nums font-normal",
                      !currentMonth && !isSelected && "text-content-muted/40",
                      isToday && !isSelected && "text-accent-400 font-medium",
                    )}
                    onClick={() => emitWithTime(date, hour, minute)}
                  >
                    {date.getDate()}
                  </Button>
                );
              })}
            </div>

            <div className="flex items-center justify-between gap-2 border-t border-control/50 pt-2">
              <div className="flex items-center gap-1 text-content-muted">
                <Clock className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                <DropdownSelect
                  controlSize="compact"
                  controlWidth="content"
                  placement="up"
                  ariaLabel="Hour"
                  label={pad2(hour)}
                  value={String(hour)}
                  onSelect={(val) => {
                    const nextHour = Number(val);
                    setHour(nextHour);
                    if (selectedDate) emitWithTime(selectedDate, nextHour, minute);
                  }}
                  options={Array.from({ length: 24 }, (_, i) => ({
                    value: String(i),
                    label: pad2(i),
                  }))}
                  menuClassName="w-20"
                />
                <span className="font-code text-compact text-content-muted">:</span>
                <DropdownSelect
                  controlSize="compact"
                  controlWidth="content"
                  placement="up"
                  ariaLabel="Minute"
                  label={pad2(minute)}
                  value={String(minute)}
                  onSelect={(val) => {
                    const nextMinute = Number(val);
                    setMinute(nextMinute);
                    if (selectedDate) emitWithTime(selectedDate, hour, nextMinute);
                  }}
                  options={Array.from({ length: 60 }, (_, i) => ({
                    value: String(i),
                    label: pad2(i),
                  }))}
                  menuClassName="w-20"
                />
              </div>

              <div className="flex items-center gap-1">
                {selectedDate && (
                  <IconButton
                    label="Clear date"
                    controlSize="compact"
                    onClick={() => {
                      onChange(null);
                      setOpen(false);
                    }}
                  >
                    <X className="h-3.5 w-3.5" />
                  </IconButton>
                )}
                <Button
                  type="button"
                  variant="ghost"
                  controlSize="compact"
                  onClick={() => {
                    const now = new Date();
                    setHour(now.getHours());
                    setMinute(now.getMinutes());
                    setViewYear(now.getFullYear());
                    setViewMonth(now.getMonth());
                    onChange(now.toISOString());
                  }}
                >
                  Now
                </Button>
              </div>
            </div>
          </div>
        </PopoverPanel>
      )}
    </div>
  );
}

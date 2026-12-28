import { useEffect, useRef } from "react";

/** Move focus when the user opens a field, never on initial page render or while typing. */
export function useFocusOnOpen<T extends HTMLElement>(open: boolean) {
  const field = useRef<T>(null);
  const wasOpen = useRef(open);
  useEffect(() => {
    if (open && !wasOpen.current) field.current?.focus({ preventScroll: true });
    wasOpen.current = open;
  }, [open]);
  return field;
}

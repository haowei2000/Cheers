import { createElement } from "react";
import type { ContextAction } from "@/components/ui/context-actions";
import { Tag as TagIcon } from "@/components/icons/actions/action-icons";

/**
 * Shared right-click menu action for attaching/removing tags on any entity with
 * a canonical `CheersUri` (`cheers:message/...`, `cheers:channel/...`,
 * `cheers:artifact/...`, `cheers:bot/...`, `cheers:host/...`).
 *
 * Plug this into any `useContextSurface` caller's `actions` list to keep tag
 * management uniform across the entire app without duplicating menu code.
 */
export function createTagContextAction(
  targetUri: string,
  onOpenPicker: (targetUri: string) => void,
): ContextAction {
  return {
    id: `manage-tags:${targetUri}`,
    label: "Manage tags",
    icon: createElement(TagIcon, { className: "size-3.5" }),
    group: "secondary",
    restoreFocus: false,
    run: () => onOpenPicker(targetUri),
  };
}

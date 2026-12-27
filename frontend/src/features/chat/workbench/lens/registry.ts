import type { KeyboardEvent, MouseEvent, ReactNode } from "react";
import type { ArtifactReferenceStore } from "../../artifacts/referenceStore";
import type { PatchOp } from "../patchOps";
import type { ContextItem } from "@/features/chat/context/contextPick";
import type { ContextAction } from "@/components/ui/context-actions";
import type { InteractionDispatcher } from "../interaction";
import type { PresentationLevel } from "@/components/ui/presentation";

export interface LensContextTarget {
  label: string;
  /** Direct resource locator URI (e.g. cheers:desk/src/main.rs or cheers:plan). */
  locator?: string;
  /** Stable code-authored DOM identity, declared with data-cheers-id. */
  inspectableId?: string;
  /** One-based JSX source line injected during preview compilation. */
  sourceLine?: number;
  /** Pre-constructed ContextItem if already resolved by the lens. */
  contextItem?: ContextItem;
  /** Fallback: YAML/JSON AST path for line resolution. */
  sourcePath?: ReadonlyArray<string | number>;
  sourceText?: string;
  /** Custom contextual actions provided by the lens element. */
  extraActions?: ContextAction[];
}

// A Lens is a generic, reusable renderer: (data, config) -> editable UI.
// Templates pick lenses declaratively (data), so a lens is the compiled "vocabulary"
// that makes data-only extensions possible. Adding a NEW kind of UI = add a lens (code);
// using existing UI = pure data in a manifest (no code).
export interface LensProps {
  /** Stable server/resource identity, shared by reply and Workbench view state. */
  resourceUri?: string;
  data: unknown;
  /** The container controls density; content and interaction contracts are shared. */
  presentation?: PresentationLevel;
  /** Channel file rendered by this lens, when there is one. */
  path?: string;
  artifactId?: string;
  /** Resource revision observed by the shared file session. */
  sourceVersion?: number;

  config: unknown;
  onChange: (next: unknown) => void;
  /** Structured edit, for a lens that knows WHICH part changed. Preferred over
   *  `onChange` for machine-edited documents: the host routes it to `fs.patch`, which
   *  keeps YAML comments across an array length change and can replay after a
   *  conflict. Absent when the host has no ops path — fall back to `onChange`. */
  onOps?: (ops: readonly PatchOp[]) => void;
  /** Suppress every edit affordance. Set by the HOST from the data's SOURCE, not by the
   *  lens: a projection read from a resource verb carries no version to write back
   *  against, so an edit control over it promises something that cannot happen. An inert
   *  onChange is not enough — the affordance itself has to be absent. Distinct from
   *  `Lens.viewOnly`, which is a lens saying it never edits ANY data. */
  readOnly?: boolean;
  requestContextPick?: (event: MouseEvent<Element> | KeyboardEvent<Element>, target: LensContextTarget) => void;
  /** Navigate the user's view to a `cheers:` locator (e.g. opening a referenced file in the Workbench). */
  openLocator?: (uri: string) => void;
  /** The channel's shared cache of referenced artifacts (title, availability, head of
   *  the source). A lens that shows references subscribes here rather than fetching;
   *  the host reports file changes to it. */
  artifactRefs?: ArtifactReferenceStore;
  /** Active state for Design Mode / DOM Inspector */
  inspectorActive?: boolean;
  /** Callback for interactive form submissions inside the lens */
  onFormSubmit?: (data: { actionId: string; formData: Record<string, unknown> }) => void;
  /** Host-owned interaction boundary; renderers never execute commands directly. */
  onInteraction?: InteractionDispatcher;
}

export interface Lens {
  id: string;
  contextPick: "granular";
  // never calls onChange (machine-written data, humans only view) — hosts hide Save,
  // so a stale snapshot can't be written back over a concurrent agent write
  viewOnly?: boolean;
  /** This lens writes each edit as it happens, through `onOps`. The host must not offer
   *  a Save: there is no unsaved buffer to flush, and a whole-document write would undo
   *  exactly what the ops path protects — the comments an array length change loses, and
   *  the concurrent agent edit a stale document would clobber. Distinct from `viewOnly`,
   *  which says the lens never edits at all. */
  savesItself?: boolean;
  render: (props: LensProps) => ReactNode;
}

const lenses: Record<string, Lens> = {};

export function registerLens(lens: Lens): void {
  lenses[lens.id] = lens;
}

export function getLens(id: string): Lens | undefined {
  return lenses[id];
}

export function lensIds(): string[] {
  return Object.keys(lenses);
}

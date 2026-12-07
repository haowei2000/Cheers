/**
 * Shared Web action-symbol source.
 *
 * Lucide is an implementation detail of the Cheers icon system. Product,
 * feature, and shared-UI code import utility/action glyphs from this module so
 * the underlying set can be audited or replaced without page-level drift.
 * Semantic buttons should still prefer `ActionButton`, which additionally owns
 * the action label, presentation, tone, and accessibility contract.
 */
export * from "lucide-react";

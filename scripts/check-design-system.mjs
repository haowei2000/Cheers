/** @file
 * Repository-wide design-system contract check.
 *
 * Validates the shared JSON contract, scans web and native implementations,
 * and exits non-zero when source code drifts from the registered primitives.
 */

import { readFile, readdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import path from "node:path";
import { auditSources, enforceAudit } from "./lib/design-system-audit.mjs";
import { auditWebsiteSources } from "./lib/website-design-audit.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const contractPath = path.join(root, "design-system/item-contract.json");
const contract = JSON.parse(await readFile(contractPath, "utf8"));
const webAuditPolicy = JSON.parse(
  await readFile(path.join(root, "design-system/web-audit.json"), "utf8")
);
const require = createRequire(path.join(root, "frontend/package.json"));
const ts = require("typescript");

const fail = (message) => {
  console.error(`design-system: ${message}`);
  process.exitCode = 1;
};

const expectedLevels = ["max", "medium", "minimal"];
const expectedControlSizes = ["comfortable", "regular", "compact"];
const expectedContentSizes = ["small", "regular", "large"];
const expectedIdentityRails = { small: "64px", regular: "96px", large: "128px" };
const expectedTypeRoles = ["code", "display", "reading", "utility"];
const expectedTypographySizes = ["minimal", "compact", "regular", "comfortable"];
const expectedNeutralForegroundLevels = {
  primary: ["content-strong", "content-primary"],
  secondary: "content-secondary",
  metadata: "content-muted",
  disabled: "enabled foreground plus opacity-50",
  inverseExceptions: ["content-on-accent", "content-on-light"],
};
const expectedCommonActionPresentations = {
  windowChrome: { back: "icon", close: "icon", more: "icon", refresh: "icon" },
  disclosure: { collapse: "icon", expand: "icon" },
  inlineEdit: { cancel: "icon", delete: "icon", edit: "icon", remove: "icon", save: "icon" },
  form: { back: "text", cancel: "text", create: "iconText", save: "iconText" },
  dialog: { back: "text", cancel: "text" },
  confirmation: { cancel: "text", delete: "iconText", remove: "iconText" },
  security: { add: "iconText", copy: "iconText", disable: "iconText", done: "iconText", enable: "iconText", link: "iconText", revoke: "iconText", setup: "iconText", unlink: "iconText", update: "iconText" },
  settings: { check: "iconText", disable: "iconText", dismiss: "text", enable: "iconText", open: "iconText", resolve: "text", restart: "iconText", retry: "iconText", review: "text", save: "iconText", signOut: "iconText", switch: "iconText", test: "text" },
  recovery: { check: "iconText", restart: "iconText", retry: "iconText", dismiss: "text", review: "text" },
};
if (contract.defaultPresentationLevel !== "medium") {
  fail("defaultPresentationLevel must remain medium");
}
if (contract.defaultControlSize !== "regular") {
  fail("defaultControlSize must remain regular");
}
if (contract.defaultContentSize !== "regular") {
  fail("defaultContentSize must remain regular");
}
if (JSON.stringify(Object.keys(contract.presentationLevels).sort()) !== JSON.stringify([...expectedLevels].sort())) {
  fail("presentationLevels must contain exactly max, medium, and minimal");
}
if (JSON.stringify(Object.keys(contract.controlSizes ?? {}).sort()) !== JSON.stringify([...expectedControlSizes].sort())) {
  fail("controlSizes must contain exactly comfortable, regular, and compact");
}
if (JSON.stringify(Object.keys(contract.contentSizes ?? {}).sort()) !== JSON.stringify([...expectedContentSizes].sort())) {
  fail("contentSizes must contain exactly small, regular, and large");
}
for (const [size, width] of Object.entries(expectedIdentityRails)) {
  if (contract.contentSizes?.[size]?.identityRail !== width) {
    fail(`contentSizes.${size}.identityRail must remain ${width}`);
  }
}
if (JSON.stringify(Object.keys(contract.visualLanguage?.typography ?? {}).sort()) !== JSON.stringify([...expectedTypeRoles].sort())) {
  fail("visualLanguage.typography must contain exactly code, display, reading, and utility");
}
if (contract.defaultTypographySize !== "regular") fail("defaultTypographySize must remain regular");
if (JSON.stringify(contract.neutralForegroundLevels) !== JSON.stringify(expectedNeutralForegroundLevels)) {
  fail("neutralForegroundLevels must keep the registered four-level Web foreground contract");
}
if (JSON.stringify(Object.keys(contract.visualLanguage?.typographySizes ?? {}).sort()) !== JSON.stringify([...expectedTypographySizes].sort())) {
  fail("visualLanguage.typographySizes must contain exactly minimal, compact, regular, and comfortable");
}
if (contract.visualLanguage?.shape?.cornerRadius !== "10px Web base with concentric inset; platform-owned on iOS and Android") {
  fail("visualLanguage.shape.cornerRadius must keep the registered Web concentric and native platform-owned shape contract");
}
if (JSON.stringify(contract.commonActionPresentations) !== JSON.stringify(expectedCommonActionPresentations)) {
  fail("commonActionPresentations must match the registered action + context mapping");
}

const ids = contract.itemKinds.map((item) => item.id);
if (new Set(ids).size !== ids.length) fail("itemKinds contains duplicate ids");
for (const item of contract.itemKinds) {
  if (!item.category || !item.platforms?.length) fail(`${item.id} is missing category or platforms`);
  for (const platform of item.platforms ?? []) {
    if (!["web", "ios", "android"].includes(platform)) fail(`${item.id} has unknown platform ${platform}`);
  }
}

const registryFiles = {
  web: "frontend/src/components/ui/presentation.tsx",
  ios: "apps/ios/Sources/UI/Components/ShellComponents.swift",
  android: "apps/android/app/src/main/java/com/cheers/android/ui/components/ItemSystem.kt"
};

/** Recursively concatenate files with an extension for cross-file assertions. */
async function sourceText(directory, extension) {
  const entries = await readdir(directory, { withFileTypes: true });
  const chunks = await Promise.all(entries.map(async (entry) => {
    const target = path.join(directory, entry.name);
    if (entry.isDirectory()) return sourceText(target, extension);
    return entry.name.endsWith(extension) ? readFile(target, "utf8") : "";
  }));
  return chunks.join("\n");
}

/** Recursively load files while preserving paths for source-located findings. */
async function sourceFiles(directory, extension) {
  const entries = await readdir(directory, { withFileTypes: true });
  const nested = await Promise.all(entries.map(async (entry) => {
    const target = path.join(directory, entry.name);
    if (entry.isDirectory()) return sourceFiles(target, extension);
    return entry.name.endsWith(extension) ? [{ path: target, source: await readFile(target, "utf8") }] : [];
  }));
  return nested.flat();
}

const webSource = await sourceText(path.join(root, "frontend/src"), ".tsx");
const webFiles = [
  ...await sourceFiles(path.join(root, "frontend/src"), ".tsx"),
  ...await sourceFiles(path.join(root, "frontend/src"), ".ts"),
].filter(({ path: file }) => !file.endsWith(".d.ts"));
const websiteFiles = [
  ...await sourceFiles(path.join(root, "website"), ".html"),
  {
    path: path.join(root, "website/editorial.css"),
    source: await readFile(path.join(root, "website/editorial.css"), "utf8"),
  },
];
const websiteAudit = auditWebsiteSources(
  websiteFiles.map(({ path: file, source }) => ({ file, source }))
);
for (const finding of websiteAudit.findings) {
  fail(`${path.relative(root, finding.file)}:${finding.line} ${finding.rule} (${finding.token})`);
}
const forbiddenTypographyClass = /\btext-(?:xs|sm|base|lg|xl|[2-9]xl|\[[^\]]*(?:px|rem|em|clamp|calc)[^\]]*\])/g;
const forbiddenGenericCodeFont = /\bfont-mono\b/g;
const forbiddenInlineFontSize = /\bfontSize\s*(?:=|:)\s*(?:\{\s*)?["']?(?:\d|clamp\(|calc\()/g;
for (const file of webFiles.filter(({ path: file }) => !/\.(?:test|preview)\.tsx$/.test(file) && !/ItemGallery(?:\.preview)?\.tsx$/.test(file))) {
  if (/<Button\b[^>]*\baction=["']retry["']/.test(file.source)) {
    fail(`${path.relative(root, file.path)} uses Button action="retry"; use ActionButton context="recovery"`);
  }
  for (const match of file.source.matchAll(forbiddenTypographyClass)) {
    const line = file.source.slice(0, match.index).split("\n").length;
    fail(`${path.relative(root, file.path)}:${line} uses a nonstandard typography class; use text-minimal, text-compact, text-regular, or text-comfortable`);
  }
  for (const match of file.source.matchAll(forbiddenGenericCodeFont)) {
    const line = file.source.slice(0, match.index).split("\n").length;
    fail(`${path.relative(root, file.path)}:${line} uses font-mono; use the registered font-code role`);
  }
  for (const match of file.source.matchAll(forbiddenInlineFontSize)) {
    const line = file.source.slice(0, match.index).split("\n").length;
    fail(`${path.relative(root, file.path)}:${line} uses a literal fontSize; use a registered typography CSS variable`);
  }
}
const webCss = await readFile(path.join(root, "frontend/src/index.css"), "utf8");
for (const match of webCss.matchAll(/^\s*color:\s*#(?:d4d4d8|71717a|52525b|3f3f46)\b/gm)) {
  const line = webCss.slice(0, match.index).split("\n").length;
  fail(`frontend/src/index.css:${line} uses a neutral foreground outside zinc-50/100/200/400`);
}
for (const match of webCss.matchAll(/font-size:\s*([^;]+);/g)) {
  if (/^var\(--type-(?:minimal|compact|regular|comfortable)-size\)$/.test(match[1].trim())) continue;
  const line = webCss.slice(0, match.index).split("\n").length;
  fail(`frontend/src/index.css:${line} uses a nonstandard font-size declaration`);
}
const iosSource = await sourceText(path.join(root, "apps/ios/Sources"), ".swift");
const androidSource = await sourceText(path.join(root, "apps/android/app/src/main/java"), ".kt");
const legacyCounts = {
  iosDirectButtonCalls: (iosSource.match(/\bButton\s*\(/g) ?? []).length,
  androidDirectButtonCalls: (androidSource.match(/\b(?:Button|IconButton|TextButton|FilledTonalButton)\s*\(/g) ?? []).length,
};
for (const [name, count] of Object.entries(legacyCounts)) {
  const ceiling = contract.legacyBaselines?.[name];
  if (typeof ceiling !== "number") fail(`missing legacy baseline ${name}`);
  else if (count > ceiling) fail(`${name} increased from ceiling ${ceiling} to ${count}; use a shared design-system primitive`);
}

const webAudit = auditSources(
  webFiles.map(({ path: file, source }) => ({ file, source })),
  ts,
  webAuditPolicy
);
for (const error of enforceAudit(webAudit, webAuditPolicy)) fail(`Web audit: ${error}`);
if (process.exitCode) {
  const exceededRules = new Set(
    Object.entries(webAudit.violations)
      .filter(([rule, count]) => count > (webAuditPolicy.violationCeilings?.[rule] ?? -1))
      .map(([rule]) => rule)
  );
  for (const finding of webAudit.findings.filter(({ rule }) => exceededRules.has(rule)).slice(0, 100)) {
    console.error(
      `design-system: ${path.relative(root, finding.file)}:${finding.line} ${finding.rule} (${finding.token})`
    );
  }
}

const itemPrimitiveSource = await readFile(path.join(root, "frontend/src/components/ui/item.tsx"), "utf8");
const collectionPrimitiveSource = await readFile(path.join(root, "frontend/src/components/ui/collection-manager.tsx"), "utf8");
const webControlSizeSource = await readFile(path.join(root, "frontend/src/components/ui/control-size.tsx"), "utf8");
const webContentSizeSource = await readFile(path.join(root, "frontend/src/components/ui/content-size.ts"), "utf8");
for (const size of expectedControlSizes) {
  if (!webControlSizeSource.includes(size)) fail(`Web control-size registry does not mention ${size}`);
}
for (const size of expectedContentSizes) {
  if (!webContentSizeSource.includes(size)) fail(`Web content-size registry does not mention ${size}`);
}
for (const widthClass of ["w-16", "w-24", "w-32"]) {
  if (!webContentSizeSource.includes(widthClass)) fail(`Web content-size registry does not mention identity rail ${widthClass}`);
}
for (const primitive of [
  "ItemRow",
  "ItemList",
  "ItemGroup",
  "ItemSection",
  "EntityItem",
  "NavigationItem",
  "OperationsItem",
  "WorkbenchItem",
  "FileTreeItem",
  "DiffLineItem",
]) {
  if (!itemPrimitiveSource.includes(`function ${primitive}`)) fail(`Web item primitive ${primitive} is not registered`);
}
for (const primitive of [
  "CollectionManager",
  "CollectionPickerItem",
  "CollectionEditorItem",
  "CollectionDeleteItem",
  "CollectionEmptyItem",
]) {
  if (!collectionPrimitiveSource.includes(`function ${primitive}`)) fail(`Web collection primitive ${primitive} is not registered`);
}

// Business lists must declare both orthogonal inheritance axes at the container.
// This prevents rows within one list from silently falling back to unrelated sizes.
for (const file of webFiles.filter(({ path: file }) => file.includes(`${path.sep}features${path.sep}`))) {
  for (const match of file.source.matchAll(/<ItemList\b([^>]*)>/g)) {
    const attributes = match[1];
    if (attributes.includes("presentationLevel=") && attributes.includes("controlSize=")) continue;
    const line = file.source.slice(0, match.index).split("\n").length;
    fail(`${path.relative(root, file.path)}:${line} ItemList must declare presentationLevel and controlSize for inherited list anatomy`);
  }
  for (const block of file.source.matchAll(/<ItemList\b[^>]*>[\s\S]*?<\/ItemList>/g)) {
    const rawMappedChild = block[0].match(/\.map\([\s\S]{0,260}?=>\s*\(\s*<(div|p)\b/);
    if (!rawMappedChild) continue;
    const line = file.source.slice(0, block.index).split("\n").length;
    fail(`${path.relative(root, file.path)}:${line} ItemList maps a raw ${rawMappedChild[1]} wrapper; use ItemGroup or a semantic Item`);
  }
}

const iosItemPrimitiveSource = await readFile(path.join(root, "apps/ios/Sources/UI/Components/ShellComponents.swift"), "utf8");
for (const primitive of [
  "CheersItemRow",
  "CheersItemButton",
  "CheersEntityItem",
  "CheersNavigationItem",
  "CheersOperationsItem",
  "CheersWorkbenchItem",
  "CheersFileTreeItem",
  "CheersDiffLineItem",
]) {
  if (!iosItemPrimitiveSource.includes(`struct ${primitive}`)) fail(`iOS item primitive ${primitive} is not registered`);
}

// Enforce iOS UI Pyramid hygiene across all Views/*.swift:
// no raw SecureField, no raw danger-colored error labels, no raw .red/.green/.orange,
// and no Dynamic Type caps.
const iosViewsDir = path.join(root, "apps/ios/Sources/Views");
const iosViewNames = (await readdir(iosViewsDir)).filter((name) => name.endsWith(".swift")).sort();
for (const name of iosViewNames) {
  const filePath = path.join(iosViewsDir, name);
  const rel = path.relative(root, filePath);
  const source = await readFile(filePath, "utf8");
  const lines = source.split("\n");
  lines.forEach((lineText, idx) => {
    const lineNo = idx + 1;
    if (/(?<!Cheers)SecureField\s*\(/.test(lineText)) {
      fail(`${rel}:${lineNo} uses raw SecureField; use CheersSecureField`);
    }
    if (/Text\(error\w*\).*Theme\.danger/.test(lineText)) {
      fail(`${rel}:${lineNo} renders raw error Text; use CheersBanner`);
    }
    if (/\.foregroundStyle\(\.(red|green|orange)\)|Color\.(red|green|orange)\b/.test(lineText)) {
      fail(`${rel}:${lineNo} uses raw color literal; use Theme.danger/online/warning`);
    }
    if (/\.dynamicTypeSize\(\.\.\./.test(lineText)) {
      fail(`${rel}:${lineNo} caps Dynamic Type size; allow full accessibility scaling`);
    }
    if (/\.presentationDetents\(\s*\[\s*\.medium\s*\]\s*\)/.test(lineText)) {
      fail(`${rel}:${lineNo} locks sheet to .presentationDetents([.medium]); include .large so dynamic content can expand`);
    }
  });
}

// Enforce Web/macOS rule: no native browser confirm/alert/prompt calls in feature/user views.
for (const file of webFiles) {
  const rel = path.relative(root, file.path);
  if (!rel.startsWith("frontend/src/features/") && !rel.startsWith("frontend/src/components/user/")) continue;
  if (rel.endsWith(".test.tsx") || rel.endsWith(".test.ts")) continue;
  const hasLocalConfirm = /\bfunction\s+confirm\b|\basync\s+confirm\s*\(/.test(file.source);
  const lines = file.source.split("\n");
  lines.forEach((lineText, idx) => {
    const trimmed = lineText.trim();
    if (trimmed.startsWith("//") || trimmed.startsWith("/*") || trimmed.startsWith("*") || trimmed.startsWith("{/*")) return;
    if (/\bwindow\.(confirm|alert|prompt)\s*\(/.test(lineText)) {
      fail(`${rel}:${idx + 1} uses native browser dialog; use ConfirmDialog or Dialog`);
      return;
    }
    if (!hasLocalConfirm && /(?<!function\s)(?<!\.)\b(confirm|alert|prompt)\s*\(/.test(lineText)) {
      fail(`${rel}:${idx + 1} uses native browser dialog; use ConfirmDialog or Dialog`);
    }
  });
}

// Enforce Web/macOS adaptive-sizing guardrails:
// 1. FloatingPanel must support autoFit content sizing and edge ResizeGrip (no toolbar size-button clutter).
// 2. ContentPreview must export shared ExpandableText progressive-disclosure primitive.
// 3. BotTracePanel detail views must not trap expanding outputs inside nested max-h-32/56/64 boxes.
const floatingPanelSource = await readFile(path.join(root, "frontend/src/components/ui/floating-panel.tsx"), "utf8");
if (!floatingPanelSource.includes("ResizeGrip") || !floatingPanelSource.includes("autoFit")) {
  fail("frontend/src/components/ui/floating-panel.tsx must expose ResizeGrip and autoFit for growing content");
}
const contentPreviewSource = await readFile(path.join(root, "frontend/src/components/ui/content-preview.tsx"), "utf8");
if (!contentPreviewSource.includes("export function ExpandableText")) {
  fail("frontend/src/components/ui/content-preview.tsx must export the shared ExpandableText primitive");
}
const botTraceSource = await readFile(path.join(root, "frontend/src/features/chat/BotTracePanel.tsx"), "utf8");
if (/\bmax-h-(?:32|56|64)\b/.test(botTraceSource)) {
  fail("frontend/src/features/chat/BotTracePanel.tsx uses nested max-h-32/56/64 scroll boxes; let the parent inspector scroll and provide inline expand");
}
const iosThemeSource = await readFile(path.join(root, "apps/ios/Sources/UI/Foundations/Theme.swift"), "utf8");
if (!iosThemeSource.includes("func cheersSheetDetents")) {
  fail("apps/ios/Sources/UI/Foundations/Theme.swift must define the shared cheersSheetDetents modifier");
}
const floatingLayerSource = await readFile(path.join(root, "frontend/src/components/ui/floating-layer.tsx"), "utf8");
if (!floatingLayerSource.includes("FLOATING_LAYER_Z")) {
  fail("frontend/src/components/ui/floating-layer.tsx must define FLOATING_LAYER_Z tiers for popover vs tooltip");
}
const selectPrimitiveSource = await readFile(path.join(root, "frontend/src/components/ui/select.tsx"), "utf8");
if (!selectPrimitiveSource.includes("DropdownSelect")) {
  fail("frontend/src/components/ui/select.tsx must render single-select dropdowns via DropdownSelect");
}
for (const file of webFiles.filter(({ path: filePath }) => filePath.includes(`${path.sep}features${path.sep}`))) {
  for (const match of file.source.matchAll(/<PopoverPanel\b[\s\S]{0,220}?className="([^"]*)"/g)) {
    if (/\bz-\d+\b/.test(match[1])) {
      const line = file.source.slice(0, match.index).split("\n").length;
      fail(`${path.relative(root, file.path)}:${line} overrides PopoverPanel z-index; let FloatingLayer own the z-tier`);
    }
  }
}

// A conservative regression scan for rows assembled directly in map callbacks.
// Native menu/table/tree/diff/form structures stay valid when the callsite carries
// a nearby `design-system-exempt: <reason>` comment. A mapped grouping container
// is also valid when it immediately delegates its item anatomy to a shared item.
const inlineRowPattern = /\.map\([\s\S]{0,220}?=>\s*\(\s*<(button|li|div)\b/g;
const sharedItemPattern = /<(?:ItemRow|EntityItem|NavigationItem|OperationsItem|WorkbenchItem|FileTreeItem|DiffLineItem|MessageItem|PermissionCard)\b/;
for (const file of webFiles) {
  for (const match of file.source.matchAll(inlineRowPattern)) {
    const before = file.source.slice(Math.max(0, match.index - 320), match.index);
    const after = file.source.slice(match.index, match.index + 900);
    if (before.includes("design-system-exempt:") || sharedItemPattern.test(after)) continue;
    const line = file.source.slice(0, match.index).split("\n").length;
    fail(`${path.relative(root, file.path)}:${line} maps a raw ${match[1]} row; use a shared item or add a design-system-exempt comment`);
  }
}

for (const [platform, relative] of Object.entries(registryFiles)) {
  const source = await readFile(path.join(root, relative), "utf8").catch(() => "");
  for (const level of expectedLevels) {
    if (!source.toLowerCase().includes(level)) fail(`${platform} presentation registry does not mention ${level}`);
  }
}

if (!process.exitCode) {
  const native = webAudit.native;
  const violations = webAudit.violations;
  console.log(
    `design-system: valid (${ids.length} item kinds, ${expectedLevels.length} presentation levels, ${expectedControlSizes.length} control sizes, ${expectedContentSizes.length} content sizes, ${expectedTypographySizes.length} typography sizes)`
  );
  console.log(
    `web native production: button=${native.production.button}, input=${native.production.input}, select=${native.production.select}, textarea=${native.production.textarea}`
  );
  console.log(
    `web native business: button=${native.business.button}, input=${native.business.input}, select=${native.business.select}, textarea=${native.business.textarea}`
  );
  console.log(
    `web unexempted business native: button=${webAudit.unexemptedBusinessNative.button}, input=${webAudit.unexemptedBusinessNative.input}, select=${webAudit.unexemptedBusinessNative.select}, textarea=${webAudit.unexemptedBusinessNative.textarea}`
  );
  console.log(
    `web visual debt: radius=${violations.nonStandardRadius}, full=${violations.unregisteredFullRadius}, border=${violations.restingBorder}, hardcoded-size=${violations.hardcodedControlSize}, shared-size=${violations.sharedControlSizeOverride}, shared-padding=${violations.sharedHorizontalPaddingOverride}, local-padding=${violations.sharedPaddingOverride}, shared-width=${violations.sharedControlWidthOverride}, shared-content=${violations.sharedContentSizeOverride}, row-height=${violations.nonStandardRowHeight}, identity-size=${violations.nonStandardIdentitySize}, icon-size=${violations.nonStandardIconSize}, spacing=${violations.nonStandardSpacing}, spinner-size=${violations.arbitrarySpinnerSize}, typography=${violations.nonStandardTypographySize}, button-typography=${violations.sharedButtonTypographyOverride}, detached-edit=${violations.detachedEditActionButton}, action-key=${violations.actionButtonWithoutKey}, legacy-size=${violations.legacyControlSizeProp}`
  );
  console.log(`website visual debt: files=${websiteFiles.length}, violations=${websiteAudit.findings.length}`);
}

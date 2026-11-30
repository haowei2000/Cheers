---
name: ui-pyramid
description: >-
  Organize, audit, design, preview, and refactor frontend UI using the 7-layer
  UI Pyramid (Foundations, Primitives, Components, Patterns, Templates, Pages,
  Application). Supports both English and Chinese (支持中英文). Use when
  inventorying UI components, designing a design-system or component hierarchy,
  building component preview galleries, splitting bloated components, reviewing
  layer boundaries/dependencies, or planning new UI screens.
---

# UI Pyramid / UI 金字塔

Use this skill to organize, audit, design, preview, and refactor UI around the **7-layer UI Pyramid**—from Design Tokens at the base to the full Application at the apex.

- **Language / 语言**: Respond in the user's language (Chinese or English) and keep key layer terms paired when helpful (e.g., `Primitives / 基础元素层`).
- **Project Alignment / 项目对齐**: If the repository already defines a design system (such as `cheers-design-system`), treat its tokens, sizing axes, and shared primitives as authoritative and map them onto the pyramid rather than inventing conflicting rules.

## The Seven Layers / 七个层级

| Layer / 层级 | Scope / 职责范围 | Reusability / 复用性 | State & Data / 状态与数据 | Examples / 示例 |
| :--- | :--- | :--- | :--- | :--- |
| **1. Foundations (设计基础层)** | Design Tokens, colors, typography, spacing, radii, shadows | Universal (all platforms) | Pure static tokens / CSS variables | Palette, `text-regular`, 4px grid, `rounded-sm`, `ControlSize`, `ContentSize` |
| **2. Primitives (基础元素层)** | Atomic UI building blocks | Highest (global) | Stateless or pure visual/a11y state | `Button`, `Input`, `Textarea`, `Badge`, `Avatar`, `EditorialIcon`, `Spinner`, `Separator` |
| **3. Components (组件层)** | General & composite UI components | High (cross-feature) | Local UI state (open/focus/sort/selection) | `Field`, `SearchInput`, `CheckboxField`, `RadioGroup`, `Switch`, `Breadcrumb`, `DropdownSelect`, `DataTable`, `Dialog` |
| **4. Patterns (模式层)** | Reusable interaction & domain patterns | Medium (shared patterns) | Composite UI/workflow state via props | `CollectionManager`, `SettingsCard`, `SectionNav`, `ContextActions`, `InlineEditActions`, `Banner`, `EmptyState`, `MetricCard` |
| **5. Templates (模板层)** | Page layouts & structural shells | Medium-Low (app shells) | Layout/responsive state; slot-driven | `PageLayout`, `PublicPageShell`, `DashboardLayout`, `ChatLayout` |
| **6. Pages (页面层)** | Concrete business & routed screens | Lowest (route-specific) | Route params, API queries/mutations, stores | `LoginPage`, `SettingsPage`, `FriendsPage`, `FleetPage`, `ActivityPage`, `PermissionsPage` |
| **7. Application (应用层)** | Complete product & system wiring | Top-level | Global providers, router, auth, transport, error boundary | `App`, `ThemeProvider`, `QueryClientProvider`, `Router`, global stores |

For detailed boundaries, anti-patterns, preview checklists, and audit templates, read [atomic-levels.md](./references/atomic-levels.md).

## Dependency & Boundary Rules / 依赖与边界原则

1. **Bottom-Up Composition (自底向上组合)**: Higher layers compose lower layers (`Application -> Pages -> Templates -> Patterns -> Components -> Primitives -> Foundations`). Never import a higher layer into a lower layer.
2. **Pure Foundations, Primitives & Components (底层保持纯净)**: Keep Foundations, Primitives, and Components free of API calls, router hooks, and global business stores. Pass data and callbacks via props.
3. **Slots Over Prop Explosion (用插槽替代属性爆炸)**: Templates and Patterns should expose semantic slots (`navigation`, `actions`, `children`) instead of dozens of boolean flags.
4. **Extract Before Duplicating (先抽离再复用)**: When two features build the same multi-atom control or interaction flow, promote it to `Components` or `Patterns`.
5. **Keep Pages Thin (保持页面层精简)**: Pages wire data, routes, and permissions into Templates and Patterns—avoid embedding raw token/layout hacks directly in Pages.

## Workflows / 工作流

### A. Inventory & Audit / 组件盘点与审查
1. Scan tokens, UI primitives/components, patterns, templates, pages, and app entrypoints.
2. Classify existing modules into the 7 layers using the table above.
3. Flag boundary violations (missing Foundations/Primitives, business coupling in `Components`, duplicated Patterns, or Pages bypassing Templates).
4. Output a concise 7-layer map with clickable file links and actionable recommendations.

### B. Design or Refactor / 新建或重构组件
1. Determine the target layer before writing code.
2. Compose existing lower-layer Foundations, Primitives, and Components instead of re-implementing them.
3. Define clean props, accessibility semantics (ARIA roles, keyboard, focus), and unit tests appropriate to the layer.
4. Add or update a **Component Preview** (Workflow C) covering all sizes, variants, and critical states.
5. Verify with typecheck, unit tests, lint, and design-system checks (if configured).

### C. Component Preview / 组件预览
1. **Detect or scaffold a preview surface (检测或搭建预览入口)**:
   - Reuse the project's existing gallery/preview mechanism first (e.g., Vite gallery script, `*.preview.tsx`, Storybook, or an in-app dev route).
   - If none exists, create a lightweight **UI Pyramid Gallery** organized by the 7 layers (`Foundations -> Primitives -> Components -> Patterns -> Templates -> Pages -> Application`).
2. **Cover states by layer (按层级覆盖预览状态)**:
   - **Foundations**: color swatches, typography scale, spacing/radius/size tokens.
   - **Primitives & Components**: variants, sizes, disabled, loading, focus-visible, error/invalid, interactive state.
   - **Patterns**: empty, populated, loading, error, inline edit / confirmation / navigation flows.
   - **Templates, Pages & Application**: responsive viewports (`390px`, `768px`, `1280px`) and route/provider wiring with deterministic mock fixtures.
3. **Visual verification (可视化验证)**:
   - Launch the preview server and inspect rendered output in a browser/headless screenshot when available; check for clipping, overflow, contrast, and alignment before finishing.

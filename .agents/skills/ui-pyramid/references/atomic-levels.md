# UI Pyramid Layer Reference / UI 金字塔层级参考

Detailed criteria for classifying, building, previewing, and reviewing each of the 7 layers.

---

## 1. Foundations / 设计基础层

- **Definition / 定义**: Design Tokens—colors, typography scales, font families, spacing grid, border radii, control/content size mappings.
- **Responsibilities / 职责**: Single source of truth for visual rhythm across all components.
- **Does NOT belong / 不应包含**: React/UI component markup or business logic.

## 2. Primitives / 基础元素层

- **Definition / 定义**: Fundamental indivisible UI elements (`Button`, `Input`, `Textarea`, `Text`, `Box`, `Badge`, `Avatar`, `Icon`, `Spinner`, `Separator`).
- **Responsibilities / 职责**: Apply Foundations tokens and preserve native HTML/ARIA semantics.
- **Does NOT belong / 不应包含**: Business logic, API calls, routing, multi-control workflows.
- **Testing focus / 测试重点**: Native semantics, size/variant classes, disabled/loading states, ref forwarding.

## 3. Components / 组件层

- **Definition / 定义**: General-purpose & composite UI components (`Field`, `SearchInput`, `CheckboxField`, `RadioGroup`, `Switch`, `Breadcrumb`, `DropdownSelect`, `Combobox`, `DataTable`, `Dialog`).
- **Responsibilities / 职责**: Coordinate accessibility wiring (`htmlFor`/`id`, `aria-describedby`, `role="radiogroup"`, focus trap) and local UI state (open/close, sort, filter).
- **Does NOT belong / 不应包含**: Domain data fetching, global app stores, route-specific navigation side effects.
- **Testing focus / 测试重点**: Label/control association, ARIA attributes, keyboard navigation, error/hint rendering.

## 4. Patterns / 模式层

- **Definition / 定义**: Reusable domain & interaction patterns (`CollectionManager`, `SettingsCard`, `SectionNav`, `ContextActions`, `InlineEditActions`, `Banner`, `EmptyState`, `ErrorState`, `MetricCard`).
- **Responsibilities / 职责**: Standardize recurring product interactions (search + add + inline edit + delete confirmation, section navigation, status banners, empty/error states).
- **Does NOT belong / 不应包含**: Hardcoded top-level page routes or global app bootstrap.
- **Testing focus / 测试重点**: Composite user flows, empty/loading/error/confirmation states, responsive adaptation.

## 5. Templates / 模板层

- **Definition / 定义**: Page-level layout skeletons (`PageLayout`, `PublicPageShell`, `DashboardLayout`, `ChatLayout`).
- **Responsibilities / 职责**: Own responsive grid/flex regions, scroll containers, max-width, safe-area padding, and header/sidebar/main slots.
- **Does NOT belong / 不应包含**: Specific business copy, API queries, domain state.
- **Testing focus / 测试重点**: Responsive breakpoints, landmark regions (`<header>`, `<nav>`, `<main>`), slot rendering.

## 6. Pages / 页面层

- **Definition / 定义**: Concrete business & routed screens (`LoginPage`, `SettingsPage`, `FriendsPage`, `FleetPage`, `ActivityPage`, `PermissionsPage`).
- **Responsibilities / 职责**: Connect Templates and Patterns to routers, API hooks, and state stores; handle loading/error/permission boundaries.
- **Does NOT belong / 不应包含**: Re-invented Primitive/Component markup that belongs in the shared UI kit.
- **Testing focus / 测试重点**: End-to-end user flows, data loading/error states, route transitions.

## 7. Application / 应用层

- **Definition / 定义**: Complete product & system shell (`App`, `ThemeProvider`, `QueryClientProvider`, `BrowserRouter`, global auth/realtime transport, `ErrorBoundary`).
- **Responsibilities / 职责**: Bootstrap global providers, routing table, authentication guards, theme/i18n/transport lifecycle.
- **Testing focus / 测试重点**: Auth/route guards, provider initialization, global error recovery.

---

## Component Preview Checklist / 组件预览清单

- **Layer Navigation / 七层导航**: Organize sections strictly as `Foundations -> Primitives -> Components -> Patterns -> Templates -> Pages -> Application`.
- **State Matrix / 状态矩阵**:
  - Foundations: color tokens, typography scale, spacing/radius/size steps.
  - Primitives & Components: `default`, `hover/focus`, `disabled`, `loading`, `error/invalid`, plus all supported sizes.
  - Patterns: `empty`, `loading`, `error`, `populated`, and interactive states (modal, inline edit, confirmation).
  - Templates, Pages & Application: responsive check at `390px`, `768px`, and `1280px` without horizontal overflow or clipped labels.
- **Isolation / 隔离性**: Previews for Foundations through Templates must render with deterministic mock props/fixtures—never require a live backend.

---

## Audit Output Template / 盘点输出模板

1. **Foundations (设计基础层)**: Tokens & theme files
2. **Primitives (基础元素层)**: `<Component>` (`path`) — role
3. **Components (组件层)**: `<Component>` (`path`) — composed primitives & role
4. **Patterns (模式层)**: `<Component>` (`path`) — interaction pattern
5. **Templates (模板层)**: `<Component>` (`path`) — layout regions & slots
6. **Pages (页面层)**: `<Page>` (`path`) — route & template used
7. **Application (应用层)**: `<App>` (`path`) — providers, router & global state
8. **Gaps & Recommendations (缺口与建议)**: Missing primitives, layer leaks, or extraction candidates.

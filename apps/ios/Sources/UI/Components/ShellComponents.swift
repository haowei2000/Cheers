import SwiftUI
import UIKit

/// Single native symbol vocabulary. SwiftUI remains responsible for rendering
/// SF Symbols; feature views select a semantic key instead of inventing a
/// different glyph for the same action or destination.
enum CheersSymbol {
    enum Action {
        static let add = "plus"
        static let addContext = "text.badge.plus"
        static let attachFile = "paperclip"
        static let block = "hand.raised"
        static let changeRole = "person.badge.key"
        static let close = "xmark.circle"
        static let dropdown = "chevron.down"
        static let makePrimary = "star"
        static let more = "ellipsis"
        static let moreCircle = "ellipsis.circle"
        static let picker = "chevron.up.chevron.down"
        static let removePerson = "person.badge.minus"
        static let report = "exclamationmark.bubble"
        static let search = "magnifyingglass"
        static let sort = "arrow.up.arrow.down"
    }

    enum Feature {
        static let activity = "waveform.path.ecg"
        static let agent = "desktopcomputer"
        static let artifacts = "doc.on.doc"
        static let audit = "checkmark.shield"
        static let channel = "number"
        static let channelSettings = "gearshape"
        static let cost = "dollarsign.circle"
        static let directMessage = "person.crop.circle.badge.plus"
        static let members = "person.2"
        static let modelSettings = "slider.horizontal.3"
        static let plan = "checklist"
        static let remoteWorkspace = "externaldrive.connected.to.line.below"
        static let sessions = "rectangle.stack.person.crop"
        static let taskClaims = "checkmark.seal"
        static let viewBoard = "rectangle.3.group"
    }
}

/// Existing text owns its explanation. Long press and VoiceOver expose the same
/// content on touch devices without adding a separate help button.
private struct HelpExplanation: ViewModifier {
    let content: LocalizedStringKey
    @State private var isPresented = false

    func body(content view: Content) -> some View {
        view
            .help(Text(content))
            .accessibilityHint(Text(content))
            .accessibilityAction(named: Text("Show explanation")) { isPresented = true }
            .onLongPressGesture { isPresented = true }
            .popover(isPresented: $isPresented) {
                Text(content)
                    .font(Theme.utilityFont)
                    .foregroundStyle(Theme.textPrimary)
                    .padding(Theme.space4)
                    .frame(maxWidth: 320, alignment: .leading)
                    .presentationCompactAdaptation(.popover)
            }
    }
}

extension View {
    func helpExplanation(_ content: LocalizedStringKey) -> some View {
        modifier(HelpExplanation(content: content))
    }
}

enum PresentationLevel: String, CaseIterable, Sendable {
    case max
    case medium
    case minimal
}

enum CheersItemKind: String, Sendable {
    case entity
    case navigation
    case operations
    case workbench
}

private struct PresentationLevelKey: EnvironmentKey {
    static let defaultValue: PresentationLevel = .medium
}

extension EnvironmentValues {
    var presentationLevel: PresentationLevel {
        get { self[PresentationLevelKey.self] }
        set { self[PresentationLevelKey.self] = newValue }
    }
}

extension View {
    /// Explicit item/container levels override the inherited responsive default.
    func presentationLevel(_ level: PresentationLevel) -> some View {
        environment(\.presentationLevel, level)
    }
}

/// Native SwiftUI implementation of the shared item anatomy.
struct CheersItemRow: View {
    @Environment(\.presentationLevel) private var inheritedLevel

    let title: String
    var subtitle: String? = nil
    var metadata: String? = nil
    var preview: String? = nil
    var explicitLevel: PresentationLevel? = nil
    var selected = false
    var leading: AnyView? = nil
    var criticalStatus: AnyView? = nil
    var status: AnyView? = nil
    var trailing: AnyView? = nil
    /// Interactive controls for a composite row. A row with actions must not be
    /// wrapped in `CheersItemButton`, which keeps nested SwiftUI Buttons out.
    var actions: AnyView? = nil

    private var level: PresentationLevel { explicitLevel ?? inheritedLevel }

    var body: some View {
        HStack(alignment: level == .max ? .top : .center, spacing: Theme.space2) {
            leading

            VStack(alignment: .leading, spacing: Theme.space1) {
                HStack(alignment: .firstTextBaseline, spacing: Theme.space1) {
                    Text(title)
                        .font(Theme.utilityFont(for: title, emphasized: true))
                        .foregroundStyle(Theme.textPrimary)
                        .lineLimit(1)
                    criticalStatus
                    if level != .minimal { status }
                    Spacer(minLength: Theme.space1)
                }

                if level != .minimal, let subtitle {
                    Text(subtitle)
                        .font(.subheadline)
                        .foregroundStyle(Theme.textSecondary)
                        .lineLimit(level == .max ? 2 : 1)
                }
                if level == .max, let metadata {
                    Text(metadata)
                        .font(.caption)
                        .foregroundStyle(Theme.textMuted)
                        .lineLimit(1)
                }
                if level == .max, let preview {
                    Text(preview)
                        .font(.subheadline)
                        .foregroundStyle(Theme.textBody)
                        .lineLimit(2)
                }
            }

            trailing
            actions
        }
        .padding(.horizontal, Theme.space2)
        .padding(.vertical, level == .max ? Theme.space2 : Theme.space1)
        .frame(maxWidth: .infinity, minHeight: Theme.hitMin, alignment: .leading)
        .background(selected ? Theme.bgSelected : Color.clear, in: RoundedRectangle(cornerRadius: Theme.cornerRadius))
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Single-action item. Composite items use `CheersItemRow.actions` instead.
struct CheersItemButton: View {
    let row: CheersItemRow
    let action: () -> Void

    var body: some View {
        Button { action() } label: { row }
            .buttonStyle(.plain)
    }
}

/// Native confirmation-dialog or swipe action with one shared call shape for
/// semantic roles. Keeping this primitive separate also prevents feature screens from
/// inventing button styling inside system-owned surfaces.
struct CheersConfirmationButton: View {
    let title: String
    var role: ButtonRole?
    let action: () -> Void

    var body: some View {
        Button(role: role) { action() } label: { Text(title) }
    }
}

/// Shared actions for native artifact lists and detail toolbars. Navigation and
/// disclosure labels stay with their native controls rather than borrowing verbs.
enum CheersContentAction {
    case done, retry, loadMore, addContext, attach, cancel, sendCode, useAnotherMethod, review, answer, save, add, dismiss, resendCode, confirmEmail
    var title: String {
        switch self {
        case .done: return String(localized: "Done")
        case .retry: return String(localized: "Retry")
        case .loadMore: return String(localized: "Load more")
        case .addContext: return String(localized: "Add to context")
        case .attach: return String(localized: "Attach")
        case .cancel: return String(localized: "Cancel")
        case .sendCode: return String(localized: "Send code")
        case .useAnotherMethod: return String(localized: "Use another method")
        case .review: return String(localized: "Review")
        case .answer: return String(localized: "Answer")
        case .save: return String(localized: "Save")
        case .add: return String(localized: "Add")
        case .dismiss: return String(localized: "Dismiss")
        case .resendCode: return String(localized: "Send a new code")
        case .confirmEmail: return String(localized: "Confirm email")
        }
    }
    var symbol: String {
        switch self {
        case .done: return "checkmark"
        case .retry: return "arrow.clockwise"
        case .loadMore: return "ellipsis"
        case .addContext: return "text.badge.plus"
        case .attach: return "paperclip"
        case .cancel: return "xmark"
        case .sendCode: return "paperplane"
        case .useAnotherMethod: return "arrow.left.arrow.right"
        case .review: return "chevron.right"
        case .answer: return "chevron.right"
        case .save: return "checkmark"
        case .add: return "plus"
        case .dismiss: return "xmark"
        case .resendCode: return "arrow.clockwise"
        case .confirmEmail: return "checkmark"
        }
    }
}

struct CheersContentActionButton: View {
    let action: CheersContentAction
    let perform: () -> Void
    var body: some View {
        Button(action: perform) { Label(action.title, systemImage: action.symbol) }
            .font(Theme.utilityFont(for: action.title))
            .frame(minWidth: Theme.hitMin, minHeight: Theme.hitMin)
            .accessibilityLabel(action.title)
    }
}

private struct CheersSemanticItem: View {
    let kind: CheersItemKind
    let row: CheersItemRow

    var body: some View {
        row.accessibilityIdentifier("cheers-item-\(kind.rawValue)")
    }
}

struct CheersEntityItem: View {
    let row: CheersItemRow
    var body: some View { CheersSemanticItem(kind: .entity, row: row) }
}

struct CheersNavigationItem: View {
    let row: CheersItemRow
    var body: some View { CheersSemanticItem(kind: .navigation, row: row) }
}

struct CheersOperationsItem: View {
    let row: CheersItemRow
    var body: some View { CheersSemanticItem(kind: .operations, row: row) }
}

struct CheersWorkbenchItem: View {
    let row: CheersItemRow
    var body: some View { CheersSemanticItem(kind: .workbench, row: row) }
}

/// Specialized tree row: hierarchy and NavigationLink disclosure remain native.
struct CheersFileTreeItem: View {
    let row: CheersItemRow
    var body: some View { row.accessibilityIdentifier("cheers-item-file-tree") }
}

enum CheersDiffTone: Sendable {
    case addition
    case deletion
    case hunk
    case header
    case context
}

/// Specialized diff row: preserves monospaced selection and semantic color.
struct CheersDiffLineItem: View {
    let text: String
    let tone: CheersDiffTone

    private var foreground: Color {
        switch tone {
        case .addition: .green
        case .deletion: .red
        case .hunk: .blue
        case .header: Theme.textSecondary
        case .context: Theme.textBody
        }
    }

    private var background: Color {
        switch tone {
        case .addition: Color.green.opacity(0.08)
        case .deletion: Color.red.opacity(0.08)
        case .hunk: Color.blue.opacity(0.08)
        case .header, .context: Color.clear
        }
    }

    var body: some View {
        Text(text.isEmpty ? " " : text)
            .font(.caption.monospaced())
            .foregroundStyle(foreground)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .listRowBackground(background)
            .listRowSeparator(.hidden)
            .accessibilityIdentifier("cheers-item-diff-line")
    }
}

#Preview("Item presentation levels") {
    VStack(spacing: Theme.space1) {
        ForEach(PresentationLevel.allCases, id: \.self) { level in
            CheersItemRow(
                title: "Release channel",
                subtitle: "3 unread messages",
                metadata: "Workspace · Engineering",
                preview: "Shared item anatomy across every client.",
                explicitLevel: level,
                leading: AnyView(Image(systemName: "number").frame(width: 28, height: 28)),
                criticalStatus: AnyView(Text("3").font(.caption2.bold()).padding(4).background(Theme.accent, in: RoundedRectangle(cornerRadius: Theme.cornerRadius)))
            )
        }
        CheersOperationsItem(row: CheersItemRow(
            title: "Deploy production change",
            subtitle: "Approval required",
            criticalStatus: AnyView(Image(systemName: "exclamationmark.circle.fill").foregroundStyle(Theme.warning)),
            actions: AnyView(Button {} label: { Text("Review") })
        ))
    }
    .padding()
}

#Preview("Artifact availability and actions") {
    List {
        ForEach(["Ready", "Preparing", "Expired", "Deleted", "Failed"], id: \.self) { state in
            CheersWorkbenchItem(row: CheersItemRow(
                title: "Quarterly report.pdf",
                leading: AnyView(Image(systemName: "doc")),
                criticalStatus: state == "Ready" ? nil : AnyView(Text(state)),
                status: state == "Ready" ? AnyView(Text("PDF")) : nil
            ))
        }
        CheersContentActionButton(action: .addContext) {}
        CheersContentActionButton(action: .attach) {}
    }
    .presentationLevel(.medium)
}

enum NativeFeedback {
    static func lightImpact() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    static func selection() {
        UISelectionFeedbackGenerator().selectionChanged()
    }
}

/// A pushed secondary screen using the system navigation bar and back gesture.
struct ScreenScaffold<Header: View, Content: View>: View {
    let title: String
    var titleDisplayMode: NavigationBarItem.TitleDisplayMode = .large
    @ViewBuilder var header: () -> Header
    @ViewBuilder var content: () -> Content

    init(
        title: String,
        titleDisplayMode: NavigationBarItem.TitleDisplayMode = .large,
        @ViewBuilder content: @escaping () -> Content,
        @ViewBuilder header: @escaping () -> Header
    ) {
        self.title = title
        self.titleDisplayMode = titleDisplayMode
        self.content = content
        self.header = header
    }

    init(
        title: String,
        titleDisplayMode: NavigationBarItem.TitleDisplayMode = .large,
        @ViewBuilder content: @escaping () -> Content
    ) where Header == EmptyView {
        self.title = title
        self.titleDisplayMode = titleDisplayMode
        self.header = { EmptyView() }
        self.content = content
    }

    var body: some View {
        VStack(spacing: 0) {
            header()
            content()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.bgApp)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(titleDisplayMode)
    }
}

/// Shared Apple-native grouped list template for peer tab surfaces.
struct CheersGroupedList<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        List {
            content()
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Theme.bgApp)
    }
}

/// Modal sheet template wrapping native NavigationStack, title, and background.
struct SheetScaffold<Content: View>: View {
    let title: String
    @ViewBuilder var content: () -> Content

    var body: some View {
        NavigationStack {
            content()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Theme.bgApp)
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
        }
    }
}

/// Shared async loading / empty / error pattern using native Apple controls.
struct CheersAsyncContent<Content: View>: View {
    let isLoading: Bool
    let isEmpty: Bool
    var errorMessage: String? = nil
    let emptyTitle: String
    let emptySystemImage: String
    var emptyDescription: String? = nil
    var onRetry: (() -> Void)? = nil
    @ViewBuilder var content: () -> Content

    var body: some View {
        if isLoading && isEmpty {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let errorMessage, isEmpty {
            ContentUnavailableView {
                Label("Couldn't load", systemImage: "exclamationmark.triangle")
            } description: {
                Text(errorMessage)
            } actions: {
                if let onRetry {
                    Button("Retry", action: onRetry)
                        .buttonStyle(.bordered)
                }
            }
        } else if isEmpty {
            ContentUnavailableView {
                Label(emptyTitle, systemImage: emptySystemImage)
            } description: {
                if let emptyDescription {
                    Text(emptyDescription)
                }
            }
        } else {
            content()
        }
    }
}

/// Native confirmation-dialog pattern for destructive collection actions.
private struct CheersDestructiveConfirmModifier<Item>: ViewModifier {
    let title: String
    @Binding var item: Item?
    let actionTitle: String
    var message: String? = nil
    let onConfirm: (Item) -> Void

    func body(content: Content) -> some View {
        content.alert(
            title,
            isPresented: Binding(
                get: { item != nil },
                set: { if !$0 { item = nil } }
            )
        ) {
            Button(actionTitle, role: .destructive) {
                guard let current = item else { return }
                item = nil
                onConfirm(current)
            }
            Button("Cancel", role: .cancel) {
                item = nil
            }
        } message: {
            if let message {
                Text(message)
            }
        }
    }
}

extension View {
    func cheersDestructiveConfirm<Item>(
        _ title: String,
        item: Binding<Item?>,
        actionTitle: String,
        message: String? = nil,
        onConfirm: @escaping (Item) -> Void
    ) -> some View {
        modifier(CheersDestructiveConfirmModifier(
            title: title,
            item: item,
            actionTitle: actionTitle,
            message: message,
            onConfirm: onConfirm
        ))
    }

    /// Presents `.searchable` only while a search session is active, keeping
    /// navigation bars compact when idle.
    func cheersOptionalSearch(
        text: Binding<String>,
        isPresented: Binding<Bool>,
        prompt: String
    ) -> some View {
        modifier(CheersOptionalSearchModifier(
            query: text,
            isPresented: isPresented,
            prompt: prompt
        ))
    }

    /// Triggers `action` when the user swipes inward from the right screen edge.
    func onRightEdgeSwipe(action: @escaping () -> Void) -> some View {
        onEdgeSwipe(.right, action: action)
    }

    /// Triggers `action` when the user swipes inward from `edge` (`.left` or `.right`).
    func onEdgeSwipe(_ edge: UIRectEdge, action: @escaping () -> Void) -> some View {
        background(EdgeSwipeHost(edge: edge, action: action))
    }
}

private struct EdgeSwipeHost: UIViewControllerRepresentable {
    let edge: UIRectEdge
    let action: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(edge: edge, action: action)
    }

    func makeUIViewController(context: Context) -> HostViewController {
        let controller = HostViewController()
        controller.coordinator = context.coordinator
        return controller
    }

    func updateUIViewController(_ uiViewController: HostViewController, context: Context) {
        context.coordinator.edge = edge
        context.coordinator.action = action
        uiViewController.coordinator = context.coordinator
        uiViewController.attachIfNeeded(edge: edge)
    }

    static func dismantleUIViewController(_ uiViewController: HostViewController, coordinator: Coordinator) {
        uiViewController.detach()
    }

    final class HostViewController: UIViewController {
        weak var coordinator: Coordinator?
        private weak var attachedView: UIView?
        private var recognizer: UIScreenEdgePanGestureRecognizer?

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            if let edge = coordinator?.edge {
                attachIfNeeded(edge: edge)
            }
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            detach()
        }

        func attachIfNeeded(edge: UIRectEdge) {
            guard let targetView = view.window else { return }
            if attachedView === targetView, let recognizer, recognizer.edges == edge { return }
            detach()
            let gesture = UIScreenEdgePanGestureRecognizer(
                target: coordinator,
                action: #selector(Coordinator.handlePan(_:))
            )
            gesture.edges = edge
            gesture.cancelsTouchesInView = false
            gesture.delegate = coordinator
            targetView.addGestureRecognizer(gesture)
            attachedView = targetView
            recognizer = gesture
        }

        func detach() {
            if let recognizer, let attachedView {
                attachedView.removeGestureRecognizer(recognizer)
            }
            recognizer = nil
            attachedView = nil
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var edge: UIRectEdge
        var action: () -> Void
        private var didTrigger = false

        init(edge: UIRectEdge, action: @escaping () -> Void) {
            self.edge = edge
            self.action = action
        }

        @objc func handlePan(_ recognizer: UIScreenEdgePanGestureRecognizer) {
            switch recognizer.state {
            case .began:
                didTrigger = false
            case .changed:
                guard !didTrigger, let view = recognizer.view else { return }
                let dx = recognizer.translation(in: view).x
                let crossed = edge == .left ? dx > 36 : dx < -36
                guard crossed else { return }
                didTrigger = true
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                action()
            case .ended, .cancelled, .failed:
                didTrigger = false
            default:
                break
            }
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
        ) -> Bool {
            true
        }
    }
}

private struct CheersOptionalSearchModifier: ViewModifier {
    @Binding var query: String
    @Binding var isPresented: Bool
    let prompt: String

    @ViewBuilder
    func body(content: Content) -> some View {
        if isPresented {
            content.searchable(
                text: $query,
                isPresented: $isPresented,
                placement: .navigationBarDrawer(displayMode: .always),
                prompt: prompt
            )
        } else {
            content
        }
    }
}

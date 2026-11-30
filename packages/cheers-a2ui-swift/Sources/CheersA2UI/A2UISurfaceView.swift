import SwiftUI

public struct A2UIResolvedAction: Sendable {
    public let surfaceId: String
    public let componentId: String
    public let name: String
    public let context: [String: A2UIValue]
}

public struct A2UIActionResult: Sendable {
    public let message: String?
    public let isError: Bool

    public init(message: String? = nil, isError: Bool = false) {
        self.message = message
        self.isError = isError
    }
}

public struct A2UISurfaceView: View {
    @Binding private var surface: A2UISurfaceModel
    private let onAction: (A2UIResolvedAction) async -> A2UIActionResult

    @State private var showValidation = false
    @State private var actionFeedback: String?
    @State private var actionIsError = false
    @State private var isBusy = false

    public init(
        surface: Binding<A2UISurfaceModel>,
        onAction: @escaping (A2UIResolvedAction) async -> A2UIActionResult
    ) {
        _surface = surface
        self.onAction = onAction
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            renderNode(id: surface.rootId, visited: [])

            if let actionFeedback {
                Text(actionFeedback)
                    .font(.caption)
                    .foregroundStyle(actionIsError ? Color.red : Color.green)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
    }

    private func renderNode(id: String, visited: Set<String>) -> AnyView {
        guard !visited.contains(id), visited.count < 32,
              let component = surface.components[id] else {
            return AnyView(EmptyView())
        }
        let nextVisited = visited.union([id])

        let content: AnyView
        switch component.kind {
        case .column(let children):
            content = AnyView(
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(children, id: \.self) { childId in
                        renderNode(id: childId, visited: nextVisited)
                    }
                }
            )
        case .row(let children):
            content = AnyView(
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .center, spacing: 8) {
                        ForEach(children, id: \.self) { childId in
                            renderNode(id: childId, visited: nextVisited)
                        }
                    }
                }
            )
        case .card(let child, let children):
            let ids = child.map { [$0] } ?? children
            content = AnyView(
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(ids, id: \.self) { childId in
                        renderNode(id: childId, visited: nextVisited)
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 8))
            )
        case .divider:
            content = AnyView(Divider())
        case .text(let dynamic):
            let resolved = dynamic.resolve(in: surface.data)
            let isTitle = id == "title" || id.hasSuffix(".title") || id.hasSuffix("_title")
            content = AnyView(
                Text(resolved)
                    .font(isTitle ? .headline : .body)
                    .frame(maxWidth: .infinity, alignment: .leading)
            )
        case .textField(let label, let placeholder, let path, let requiredMessage):
            let title = label?.resolve(in: surface.data) ?? ""
            let hint = placeholder?.resolve(in: surface.data) ?? title
            let binding = stringBinding(for: path)
            let isMissing = showValidation && requiredMessage != nil && binding.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            content = AnyView(
                VStack(alignment: .leading, spacing: 4) {
                    if !title.isEmpty {
                        Text(title)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(.secondary)
                    }
                    TextField(hint, text: binding)
                        .textFieldStyle(.roundedBorder)
                    if isMissing, let requiredMessage {
                        Text(requiredMessage)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }
                }
            )
        case .checkBox(let label, let path):
            let title = label?.resolve(in: surface.data) ?? ""
            content = AnyView(
                Toggle(title, isOn: boolBinding(for: path))
                    .font(.subheadline)
            )
        case .button(let childId, let fallbackLabel, let action):
            let buttonLabel = resolvedButtonLabel(childId: childId, fallback: fallbackLabel)
            let isPrimary = action?.name == "cheers.compose" || action?.name == "cheers.request" || action?.name == "cheers.execute"
            content = AnyView(
                Group {
                    if isPrimary {
                        Button(buttonLabel) {
                            trigger(componentId: id, action: action)
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(isBusy)
                    } else {
                        Button(buttonLabel) {
                            trigger(componentId: id, action: action)
                        }
                        .buttonStyle(.bordered)
                        .disabled(isBusy)
                    }
                }
            )
        case .unsupported(let name):
            content = AnyView(
                Text("Unsupported component: \(name)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            )
        }

        return AnyView(
            content
                .accessibilityLabel(component.accessibilityLabel ?? "")
                .accessibilityHint(component.accessibilityDescription ?? "")
        )
    }

    private func resolvedButtonLabel(childId: String?, fallback: A2UIDynamicString?) -> String {
        if let childId,
           let child = surface.components[childId],
           case .text(let dynamic) = child.kind {
            let text = dynamic.resolve(in: surface.data)
            if !text.isEmpty { return text }
        }
        return fallback?.resolve(in: surface.data) ?? "Action"
    }

    private func stringBinding(for path: String?) -> Binding<String> {
        Binding(
            get: {
                guard let path, let value = A2UIPath.read(path, from: .object(surface.data)) else { return "" }
                return value.stringValue ?? ""
            },
            set: { next in
                guard let path else { return }
                surface.data = A2UIPath.write(.string(next), to: path, in: surface.data)
            }
        )
    }

    private func boolBinding(for path: String?) -> Binding<Bool> {
        Binding(
            get: {
                guard let path, let value = A2UIPath.read(path, from: .object(surface.data)) else { return false }
                return value.boolValue ?? false
            },
            set: { next in
                guard let path else { return }
                surface.data = A2UIPath.write(.bool(next), to: path, in: surface.data)
            }
        )
    }

    private func hasMissingRequiredFields() -> Bool {
        for component in surface.components.values {
            if case .textField(_, _, let path, let required) = component.kind, required != nil {
                let current = path.flatMap { A2UIPath.read($0, from: .object(surface.data))?.stringValue } ?? ""
                if current.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    return true
                }
            }
        }
        return false
    }

    private func trigger(componentId: String, action: A2UIAction?) {
        guard let action else { return }
        if action.name == "cheers.compose" || action.name == "cheers.request" || action.name == "cheers.execute" {
            showValidation = true
            if hasMissingRequiredFields() {
                actionIsError = true
                actionFeedback = "Please fill in the required fields."
                return
            }
        }
        let resolved = A2UIPath.resolveContext(.object(action.context), in: surface.data).objectValue ?? [:]
        let event = A2UIResolvedAction(
            surfaceId: surface.id,
            componentId: componentId,
            name: action.name,
            context: resolved
        )
        Task {
            isBusy = true
            defer { isBusy = false }
            let result = await onAction(event)
            actionIsError = result.isError
            actionFeedback = result.message
        }
    }
}

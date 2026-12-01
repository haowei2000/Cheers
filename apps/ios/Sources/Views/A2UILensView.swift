import CheersA2UI
import SwiftUI

struct A2UILensView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL

    let channelId: String
    let path: String
    let data: JSONValue?
    let rawContent: String

    @State private var document: A2UIDocument?
    @State private var parseError: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.space4) {
                if let document {
                    ForEach(document.surfaces.indices, id: \.self) { index in
                        A2UISurfaceView(
                            surface: Binding(
                                get: { document.surfaces[index] },
                                set: { self.document?.surfaces[index] = $0 }
                            )
                        ) { action in
                            await handleAction(action)
                        }
                    }
                } else if let parseError {
                    ContentUnavailableView {
                        Label("Invalid A2UI resource", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(parseError)
                    }
                } else {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                }
            }
            .padding(Theme.space4)
        }
        .background(Theme.bgApp)
        .onAppear { parseIfNeeded() }
        .onChange(of: rawContent) { _, _ in
            document = nil
            parseIfNeeded()
        }
    }

    private func parseIfNeeded() {
        guard document == nil else { return }
        do {
            if let data {
                document = try A2UIDocument.parse(data.a2uiValue)
            } else {
                document = try A2UIDocument.parse(data: Data(rawContent.utf8))
            }
            parseError = nil
        } catch {
            parseError = error.localizedDescription
        }
    }

    private func handleAction(_ action: A2UIResolvedAction) async -> A2UIActionResult {
        switch action.name {
        case "cheers.open", "cheers.openNative":
            if let raw = action.context["uri"]?.stringValue, let url = URL(string: raw) {
                openURL(url)
                return A2UIActionResult()
            }
            return A2UIActionResult(message: "No valid URI provided.", isError: true)

        case "cheers.compose":
            let actionId = action.context["actionId"]?.stringValue ?? "a2ui.action"
            let payloadData = (try? JSONEncoder().encode(action.context["payload"] ?? .object([:])))
                .flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
            let content = "[\(actionId)]\n```json\n\(payloadData)\n```"
            do {
                _ = try await app.api?.sendMessage(channelId: channelId, SendMessageRequest(content: content))
                return A2UIActionResult(message: "Sent to channel", isError: false)
            } catch {
                return A2UIActionResult(message: error.localizedDescription, isError: true)
            }

        default:
            return A2UIActionResult(message: "Action \(action.name) triggered", isError: false)
        }
    }
}

private extension JSONValue {
    var a2uiValue: A2UIValue {
        switch self {
        case .null: return .null
        case .bool(let value): return .bool(value)
        case .number(let value): return .number(value)
        case .string(let value): return .string(value)
        case .array(let items): return .array(items.map(\.a2uiValue))
        case .object(let dict): return .object(dict.mapValues(\.a2uiValue))
        }
    }
}

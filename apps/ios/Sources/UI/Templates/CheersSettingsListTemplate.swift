import SwiftUI

/// Layer 5 (Templates): Standard inset-grouped settings & detail list shell
/// with an optional top error/status banner slot and consistent `Theme.bgApp` canvas.
struct CheersSettingsListTemplate<Content: View>: View {
    let title: LocalizedStringKey
    var errorMessage: String? = nil
    var onDismissError: (() -> Void)? = nil
    @ViewBuilder let content: () -> Content

    var body: some View {
        List {
            if let errorMessage, !errorMessage.isEmpty {
                Section {
                    CheersBanner(
                        severity: .error,
                        message: errorMessage,
                        onDismiss: onDismissError
                    )
                }
            }
            content()
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .cheersScrollEdgeEffect(.vertical)
        .background(Theme.bgApp)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
    }
}

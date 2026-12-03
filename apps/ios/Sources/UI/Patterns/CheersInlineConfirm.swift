import SwiftUI

/// Layer 4 (Patterns): Two-step inline confirmation for destructive actions
/// (Delete / Revoke) so a single accidental tap never mutates server state.
struct CheersInlineConfirm: View {
    let triggerTitle: LocalizedStringKey
    var confirmPrompt: LocalizedStringKey = "Confirm?"
    var confirmTitle: LocalizedStringKey = "Confirm"
    var isBusy: Bool = false
    let onConfirm: () -> Void

    @State private var isConfirming = false

    var body: some View {
        if isConfirming {
            HStack(spacing: Theme.space2) {
                Text(confirmPrompt)
                    .font(.caption)
                    .foregroundStyle(Theme.danger)
                CheersButton(
                    title: "Cancel",
                    variant: .secondary,
                    isDisabled: isBusy
                ) {
                    isConfirming = false
                }
                CheersButton(
                    title: confirmTitle,
                    variant: .destructive,
                    isLoading: isBusy
                ) {
                    onConfirm()
                }
            }
        } else {
            CheersButton(
                title: triggerTitle,
                systemImage: "trash",
                variant: .destructive,
                isDisabled: isBusy
            ) {
                isConfirming = true
            }
        }
    }
}

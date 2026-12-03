import SwiftUI

/// Layer 4 (Patterns): Two-step inline confirmation for destructive actions
/// (Delete / Revoke) so a single accidental tap never mutates server state.
struct CheersInlineConfirm: View {
    let triggerTitle: LocalizedStringKey
    var confirmPrompt: LocalizedStringKey = "Confirm?"
    var confirmTitle: LocalizedStringKey = "Confirm"
    var isBusy: Bool = false
    let onConfirm: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isConfirming = false

    var body: some View {
        Group {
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
                        toggleConfirming(false)
                    }
                    CheersButton(
                        title: confirmTitle,
                        variant: .destructive,
                        isLoading: isBusy
                    ) {
                        onConfirm()
                    }
                }
                .transition(.opacity)
            } else {
                CheersButton(
                    title: triggerTitle,
                    systemImage: "trash",
                    variant: .destructive,
                    isDisabled: isBusy
                ) {
                    toggleConfirming(true)
                }
                .transition(.opacity)
            }
        }
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.18), value: isConfirming)
    }

    private func toggleConfirming(_ next: Bool) {
        if reduceMotion {
            isConfirming = next
        } else {
            withAnimation(.easeInOut(duration: 0.18)) { isConfirming = next }
        }
    }
}

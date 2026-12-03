import SwiftUI

enum CheersButtonVariant {
    case primary
    case secondary
    case destructive
    case plain
}

/// Layer 2 (Primitives): Shared semantic action button for iOS screens.
/// Enforces the 44pt HIG hit floor, utility typography, and Cheers corner radius
/// without forcing feature pages to call raw `Button(...)` with ad-hoc styling.
struct CheersButton: View {
    let title: LocalizedStringKey
    var systemImage: String?
    var variant: CheersButtonVariant = .primary
    var isLoading: Bool = false
    var isDisabled: Bool = false
    var fullWidth: Bool = false
    let action: () -> Void

    var body: some View {
        buttonBody
            .font(Theme.utilityFont)
            .frame(maxWidth: fullWidth ? .infinity : nil, minHeight: Theme.hitMin)
            .disabled(isDisabled || isLoading)
    }

    @ViewBuilder
    private var buttonBody: some View {
        switch variant {
        case .primary:
            Button(action: action) { labelContent }
                .buttonStyle(.borderedProminent)
                .tint(Theme.accent)
        case .secondary:
            Button(action: action) { labelContent }
                .buttonStyle(.bordered)
        case .destructive:
            Button(role: .destructive, action: action) { labelContent }
                .buttonStyle(.bordered)
                .tint(Theme.danger)
        case .plain:
            Button(action: action) { labelContent }
                .buttonStyle(.plain)
                .foregroundStyle(Theme.accent)
        }
    }

    @ViewBuilder
    private var labelContent: some View {
        HStack(spacing: Theme.space2) {
            if isLoading {
                ProgressView()
                    .controlSize(.small)
            } else if let systemImage {
                Image(systemName: systemImage)
            }
            Text(title)
        }
        .frame(maxWidth: fullWidth ? .infinity : nil)
    }
}

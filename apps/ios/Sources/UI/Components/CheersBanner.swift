import SwiftUI

enum CheersBannerSeverity {
    case info
    case success
    case warning
    case error

    var symbol: String {
        switch self {
        case .info: return "info.circle.fill"
        case .success: return "checkmark.circle.fill"
        case .warning: return "exclamationmark.triangle.fill"
        case .error: return "xmark.octagon.fill"
        }
    }

    var tint: Color {
        switch self {
        case .info: return Theme.accent
        case .success: return Theme.online
        case .warning: return Theme.warning
        case .error: return Theme.danger
        }
    }
}

/// Layer 3 (Components): Inline status/error banner with optional action and dismiss.
struct CheersBanner: View {
    let severity: CheersBannerSeverity
    let message: String
    var actionTitle: String?
    var onAction: (() -> Void)?
    var onDismiss: (() -> Void)?

    var body: some View {
        HStack(alignment: .top, spacing: Theme.space2) {
            Image(systemName: severity.symbol)
                .foregroundStyle(severity.tint)
                .padding(.top, 2)

            Text(message)
                .font(Theme.utilityFont)
                .foregroundStyle(Theme.textPrimary)
                .frame(maxWidth: .infinity, alignment: .leading)

            if let actionTitle, let onAction {
                CheersButton(title: LocalizedStringKey(actionTitle), variant: .plain, action: onAction)
            }

            if let onDismiss {
                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Theme.textSecondary)
                        .frame(minWidth: Theme.hitMin, minHeight: Theme.hitMin)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Dismiss"))
            }
        }
        .padding(Theme.space3)
        .background(severity.tint.opacity(0.12), in: RoundedRectangle(cornerRadius: Theme.cornerRadius))
    }
}

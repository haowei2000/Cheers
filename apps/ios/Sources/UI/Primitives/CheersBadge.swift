import SwiftUI

enum CheersBadgeTone {
    case neutral
    case accent
    case success
    case warning
    case danger

    var foreground: Color {
        switch self {
        case .neutral: return Theme.textSecondary
        case .accent: return Theme.accent
        case .success: return Theme.online
        case .warning: return Theme.warning
        case .danger: return Theme.danger
        }
    }

    var background: Color {
        foreground.opacity(0.14)
    }
}

/// Layer 2 (Primitives): Compact status/category pill using semantic system colors.
struct CheersBadge: View {
    let text: String
    var tone: CheersBadgeTone = .neutral

    var body: some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(tone.foreground)
            .padding(.horizontal, Theme.space2)
            .padding(.vertical, 3)
            .background(tone.background, in: RoundedRectangle(cornerRadius: Theme.cornerRadius))
    }
}

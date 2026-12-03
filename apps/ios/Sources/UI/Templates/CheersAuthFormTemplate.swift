import SwiftUI

/// Layer 5 (Templates): Responsive centered container for authentication and onboarding forms.
/// Adapts top spacing for Accessibility Dynamic Type sizes and owns keyboard dismissal + `Theme.bgApp`.
struct CheersAuthFormTemplate<Header: View, Content: View, Footer: View>: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    @ViewBuilder let header: () -> Header
    @ViewBuilder let content: () -> Content
    @ViewBuilder let footer: () -> Footer

    var body: some View {
        ScrollView {
            VStack(spacing: Theme.space5) {
                header()
                content()
                footer()
            }
            .padding(.horizontal, Theme.space5)
            .padding(.top, dynamicTypeSize.isAccessibilitySize ? Theme.space5 : 64)
            .frame(maxWidth: 420)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .cheersScrollEdgeEffect(.vertical)
        .background(Theme.bgApp)
    }
}

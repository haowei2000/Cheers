import SwiftUI

/// Layer 2 (Primitives): Password input with an accessible show/hide toggle
/// meeting the 44pt HIG minimum touch target.
struct CheersSecureField: View {
    let title: LocalizedStringKey
    @Binding var text: String
    var prompt: Text?

    @State private var isRevealed = false

    var body: some View {
        HStack(spacing: Theme.space2) {
            Group {
                if isRevealed {
                    TextField(title, text: $text, prompt: prompt)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } else {
                    SecureField(title, text: $text, prompt: prompt)
                }
            }
            .frame(maxWidth: .infinity)

            Button {
                isRevealed.toggle()
            } label: {
                Image(systemName: isRevealed ? "eye.slash" : "eye")
                    .foregroundStyle(Theme.textSecondary)
                    .frame(minWidth: Theme.hitMin, minHeight: Theme.hitMin)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isRevealed ? Text("Hide password") : Text("Show password"))
        }
    }
}

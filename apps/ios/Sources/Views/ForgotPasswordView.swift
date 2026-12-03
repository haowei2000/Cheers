import SwiftUI

/// Request a password-reset email code, then continue to `ResetPasswordView`.
struct ForgotPasswordView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss

    @Binding var server: String
    @State private var email = ""
    @State private var isBusy = false
    @State private var errorText: String?
    @State private var sent = false
    @State private var showReset = false

    var body: some View {
        NavigationStack {
            Form {
                if sent {
                    Section {
                        Text("If \(email) has an account, a reset code has been sent. Enter it on the next screen.")
                            .font(.subheadline)
                            .foregroundStyle(Theme.textSecondary)
                    }
                    Section {
                        Button("Enter code") { showReset = true }
                        Button("Back to sign in", role: .cancel) { dismiss() }
                    }
                } else {
                    Section {
                        TextField("Email", text: $email)
                            .textContentType(.emailAddress)
                            .keyboardType(.emailAddress)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }
                        .helpExplanation("We'll email a one-time code. This never reveals whether the address is registered.")
                    if let errorText {
                        Section { CheersBanner(severity: .error, message: errorText) }
                    }
                    Section {
                        CheersButton(
                            title: "Send reset code",
                            variant: .primary,
                            isLoading: isBusy,
                            isDisabled: email.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                            fullWidth: true
                        ) {
                            Task { await send() }
                        }
                    }
                }
            }
            .navigationTitle("Reset password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
            .sheet(isPresented: $showReset) {
                ResetPasswordView(server: $server, initialEmail: email)
                    .environment(app)
            }
        }
    }

    private func send() async {
        guard !isBusy else { return }
        isBusy = true
        errorText = nil
        defer { isBusy = false }
        do {
            try await app.forgotPassword(
                server: server,
                email: email.trimmingCharacters(in: .whitespacesAndNewlines)
            )
            sent = true
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }
}

/// Consume an email reset code and set a new password.
struct ResetPasswordView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss

    @Binding var server: String
    var initialEmail: String = ""

    @State private var email = ""
    @State private var code = ""
    @State private var password = ""
    @State private var confirm = ""
    @State private var isBusy = false
    @State private var errorText: String?
    @State private var done = false

    var body: some View {
        NavigationStack {
            Form {
                if done {
                    Section {
                        Text("Password updated. Sign in with your new password.")
                            .foregroundStyle(Theme.textSecondary)
                    }
                    Section {
                        Button("Back to sign in") { dismiss() }
                    }
                } else {
                    Section {
                        TextField("Email", text: $email)
                            .textContentType(.emailAddress)
                            .keyboardType(.emailAddress)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        TextField("Reset code", text: $code)
                            .textContentType(.oneTimeCode)
                            .textInputAutocapitalization(.characters)
                            .autocorrectionDisabled()
                        CheersSecureField(title: "New password (12+ chars)", text: $password)
                            .textContentType(.newPassword)
                        CheersSecureField(title: "Confirm password", text: $confirm)
                            .textContentType(.newPassword)
                    } footer: {
                        if !password.isEmpty && password.count < 12 {
                            Text("Password must be at least 12 characters.")
                                .foregroundStyle(Theme.danger)
                        } else if !confirm.isEmpty && password != confirm {
                            Text("Passwords do not match.")
                                .foregroundStyle(Theme.danger)
                        } else {
                            Text("Enter the reset code and choose a password of at least 12 characters.")
                        }
                    }
                    if let errorText {
                        Section { CheersBanner(severity: .error, message: errorText) }
                    }
                    Section {
                        CheersButton(
                            title: "Set new password",
                            variant: .primary,
                            isLoading: isBusy,
                            isDisabled: !canSubmit,
                            fullWidth: true
                        ) {
                            Task { await submit() }
                        }
                    }
                }
            }
            .navigationTitle("Enter code")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
            .onAppear {
                if email.isEmpty { email = initialEmail }
            }
        }
    }

    private var canSubmit: Bool {
        !email.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && password.count >= 12
            && password == confirm
    }

    private func submit() async {
        guard canSubmit, !isBusy else { return }
        isBusy = true
        errorText = nil
        defer { isBusy = false }
        do {
            try await app.resetPassword(
                server: server,
                email: email.trimmingCharacters(in: .whitespacesAndNewlines),
                code: code.trimmingCharacters(in: .whitespacesAndNewlines),
                newPassword: password
            )
            done = true
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }
}

import SwiftUI
import AuthenticationServices
import CryptoKit
import UIKit

struct LoginView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    @State private var server = AppModel.defaultServerURL
    @State private var username = ""
    @State private var password = ""
    @State private var factorCode = ""
    @State private var factorMethod: FactorMethod = .code
    @State private var factorChallenge: FactorChallenge?
    @State private var emailHint: String?
    @State private var emailSent = false
    @State private var rememberDevice = true
    @State private var isBusy = false
    @State private var errorText: String?
    @State private var appleEnabled = false
    @State private var googleEnabled = false
    @State private var githubEnabled = false
    @State private var capabilityLoaded = false
    @State private var capabilityError: String?
    @State private var showAdvancedServer = false
    @State private var registrationEnabled = false
    @State private var appleChallenge: AppleChallenge?
    @State private var showingRegistration = false
    @State private var showingForgotPassword = false
    @State private var passkeyController = PasskeyController()
    @State private var oauthSession = OAuthSession()
    @State private var appleSignInCoordinator = AppleSignInCoordinator()
    @FocusState private var focusedField: Field?

    private enum Field { case server, username, password, factor }
    private enum FactorMethod: String { case code, password }

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(spacing: 0) {
                    Spacer(minLength: dynamicTypeSize.isAccessibilitySize ? 16 : 36)

                    VStack(spacing: Theme.space5) {
                        header
                        if factorChallenge != nil {
                            factorCard
                        } else {
                            card
                        }
                    }
                    .frame(maxWidth: 380)

                    Spacer(minLength: 28)

                    if factorChallenge == nil {
                        bottomFooter
                    } else {
                        legalLinks
                    }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 16)
                .frame(maxWidth: .infinity)
                .frame(minHeight: geo.size.height)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Theme.bgApp)
        .sheet(isPresented: $showingRegistration) {
            RegisterView(
                server: $server,
                openRegistration: registrationEnabled
            )
            .environment(app)
        }
        .sheet(isPresented: $showingForgotPassword) {
            ForgotPasswordView(server: $server)
                .environment(app)
        }
        .onAppear {
            server = app.serverURLString
        }
        .task(id: server) {
            try? await Task.sleep(for: .milliseconds(350))
            guard !Task.isCancelled else { return }
            await loadAppleCapability()
        }
    }

    private var header: some View {
        VStack(spacing: Theme.space2) {
            Image("CheersBrandIcon")
                .resizable()
                .scaledToFit()
                .frame(width: 56, height: 56)
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                .accessibilityHidden(true)

            Text(factorChallenge == nil ? "Cheers" : "Verify your identity")
                .font(Theme.displayFont(for: factorChallenge == nil ? "Cheers" : "Verify your identity"))
                .tracking(-0.4)
                .foregroundStyle(Theme.textPrimary)
                .multilineTextAlignment(.center)

            if factorChallenge != nil {
                Text("Complete two-factor verification to continue.")
                    .font(.subheadline)
                    .foregroundStyle(Theme.textMuted)
                    .multilineTextAlignment(.center)
            }
        }
    }

    private var card: some View {
        VStack(spacing: Theme.space4) {
            field("Username or email", text: $username, placeholder: "admin", field: .username)
                .textContentType(.username)

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Password")
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(Theme.textSecondary)
                    Spacer()
                    Button("Forgot password?") {
                        focusedField = nil
                        showingForgotPassword = true
                    }
                    .font(.footnote.weight(.semibold))
                    .buttonStyle(.plain)
                    .foregroundStyle(Theme.accentHover)
                    .disabled(isBusy)
                }
                CheersSecureField(title: "••••••••", text: $password)
                    .textContentType(.password)
                    .focused($focusedField, equals: .password)
                    .submitLabel(.go)
                    .onSubmit { submit() }
                    .padding(.horizontal, 12)
                    .frame(minHeight: Theme.hitMin)
                    .background(Theme.bgRaised)
                    .clipShape(RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous)
                            .stroke(focusedField == .password ? Theme.accentHover.opacity(0.6) : Theme.borderStrong, lineWidth: 1)
                    )
            }

            if let errorText {
                Label(errorText, systemImage: "exclamationmark.circle.fill")
                    .font(.footnote)
                    .foregroundStyle(Theme.danger)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityElement(children: .combine)
            }

            Button(action: submit) {
                HStack(spacing: 8) {
                    if isBusy {
                        ProgressView()
                            .controlSize(.small)
                            .tint(.white)
                    }
                    Text(isBusy ? "Signing in…" : "Sign in")
                        .font(.subheadline.weight(.medium))
                }
                .frame(maxWidth: .infinity)
                .frame(minHeight: Theme.hitMin)
                .background(canSubmit ? Theme.accent : Theme.accent.opacity(0.35))
                .foregroundStyle(.white.opacity(canSubmit ? 1 : 0.75))
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            }
            .buttonStyle(.plain)
            .disabled(!canSubmit || isBusy)

            if showsAlternateSignIn {
                authDivider
            }

            if !capabilityLoaded {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Checking sign-in options…")
                        .font(.footnote)
                        .foregroundStyle(Theme.textSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
            } else if let capabilityError {
                Button {
                    Task { await loadAppleCapability() }
                } label: {
                    Label(capabilityError, systemImage: "arrow.clockwise")
                        .font(.footnote)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.plain)
                .foregroundStyle(Theme.warning)
            }

            if capabilityLoaded && (appleEnabled || googleEnabled || githubEnabled) {
                HStack(spacing: Theme.space4) {
                    if appleEnabled {
                        loginProviderButton(.apple)
                    }
                    if googleEnabled {
                        loginProviderButton(.google)
                    }
                    if githubEnabled {
                        loginProviderButton(.github)
                    }
                }
                .frame(maxWidth: .infinity)
            }
        }
    }

    private var authDivider: some View {
        HStack(spacing: Theme.space3) {
            Rectangle().fill(Theme.border).frame(height: 0.5)
            Text("or continue with")
                .font(.caption)
                .foregroundStyle(Theme.textMuted)
                .fixedSize()
            Rectangle().fill(Theme.border).frame(height: 0.5)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Other sign-in options")
    }

    private enum LoginProvider: Equatable {
        case apple, google, github

        var title: String {
            switch self {
            case .apple: "Sign in with Apple"
            case .google: "Continue with Google"
            case .github: "Continue with GitHub"
            }
        }

        var asset: String {
            switch self {
            case .apple: "AppleLoginMark"
            case .google: "GoogleMark"
            case .github: "GitHubMark"
            }
        }
    }

    private func loginProviderButton(_ provider: LoginProvider) -> some View {
        Button { submit(provider) } label: {
            Image(provider.asset)
                .resizable()
                .renderingMode(provider == .google ? .original : .template)
                .scaledToFit()
                .frame(width: provider == .apple ? 48 : 22, height: provider == .apple ? 48 : 22)
                .frame(width: 48, height: 48)
                .background(providerBackground(provider))
                .foregroundStyle(providerForeground(provider))
                .accessibilityHidden(true)
            .clipShape(RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous)
                    .stroke(Theme.borderStrong, lineWidth: 1)
            }
        }
        .buttonStyle(.plain)
        .disabled(isBusy || (provider == .apple && appleChallenge == nil))
        .accessibilityLabel(provider.title)
        .accessibilityHint(provider == .apple ? "Uses the Apple account signed in on this device" : "")
    }

    private func providerBackground(_ provider: LoginProvider) -> Color {
        guard provider == .apple else { return Theme.bgRaised }
        return colorScheme == .dark ? .white : .black
    }

    private func providerForeground(_ provider: LoginProvider) -> Color {
        guard provider == .apple else { return Theme.textPrimary }
        return colorScheme == .dark ? .black : .white
    }

    private func submit(_ provider: LoginProvider) {
        switch provider {
        case .apple: submitApple()
        case .google: submitOAuth(provider: "google")
        case .github: submitOAuth(provider: "github")
        }
    }

    private var showsAlternateSignIn: Bool {
        !capabilityLoaded || capabilityError != nil || appleEnabled || googleEnabled || githubEnabled
    }

    private var bottomFooter: some View {
        let identity = ServerIdentity.resolve(server)
        return VStack(spacing: 8) {
            if showAdvancedServer {
                VStack(alignment: .leading, spacing: Theme.space2) {
                    field("Server URL", text: $server, placeholder: AppModel.defaultServerURL, field: .server)
                        .keyboardType(.URL)
                        .textContentType(.URL)
                    if identity.kind == .custom {
                        Label("Accounts and data on this server may differ from Cheers Cloud.", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption)
                            .foregroundStyle(Theme.warning)
                    }
                }
                .frame(maxWidth: 380)
                .padding(.bottom, 4)
                .transition(.opacity)
            }

            Button {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showAdvancedServer.toggle()
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "network")
                        .accessibilityHidden(true)
                    Text("Server · \(identity.title)")
                        .lineLimit(1)
                    Image(systemName: showAdvancedServer ? "chevron.up" : "chevron.down")
                        .font(.caption2)
                        .accessibilityHidden(true)
                }
                .font(.caption)
                .foregroundStyle(identity.kind == .custom ? Theme.warning : Theme.textMuted)
                .padding(.horizontal, 12)
                .frame(minHeight: 32)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("server-identity-card")
            .accessibilityLabel("Server, \(identity.title)")
            .accessibilityHint(showAdvancedServer ? "Hides server settings" : "Shows server settings")

            HStack(spacing: 8) {
                Button("Create account") {
                    focusedField = nil
                    showingRegistration = true
                }
                .buttonStyle(.plain)
                .accessibilityHint(
                    registrationEnabled
                        ? "Opens account registration"
                        : "An invitation is required on this server"
                )

                Text("·").accessibilityHidden(true)
                Link("Privacy", destination: AppModel.privacyPolicyURL)
                Text("·").accessibilityHidden(true)
                Link("Support", destination: AppModel.supportURL)
            }
            .font(.caption)
            .foregroundStyle(Theme.textMuted)
        }
        .frame(maxWidth: .infinity)
    }

    private var factorCard: some View {
        VStack(spacing: 14) {
            Text(factorHelpText)
                .font(.subheadline)
                .foregroundStyle(Theme.textSecondary)
                .frame(maxWidth: .infinity, alignment: .leading)

            if hasCodeFactor && hasPasswordFactor {
                Picker("Verification method", selection: $factorMethod) {
                    Text("Code").tag(FactorMethod.code)
                    Text("Password").tag(FactorMethod.password)
                }
                .pickerStyle(.segmented)
                .onChange(of: factorMethod) { _, _ in factorCode = "" }
            }

            if hasTypedFactor {
                VStack(alignment: .leading, spacing: 6) {
                    Text(factorMethod == .password ? "Password" : "Verification code")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(Theme.textSecondary)
                    Group {
                        if factorMethod == .password {
                            CheersSecureField(title: "Account password", text: $factorCode)
                                .textContentType(.password)
                        } else {
                            TextField(factorPlaceholder, text: $factorCode)
                                .textContentType(.oneTimeCode)
                                .keyboardType(.asciiCapable)
                                .textInputAutocapitalization(.characters)
                                .autocorrectionDisabled()
                        }
                    }
                    .focused($focusedField, equals: .factor)
                    .submitLabel(.go)
                    .onSubmit { submitFactor() }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .background(Theme.bgRaised)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .stroke(focusedField == .factor ? Theme.accentHover.opacity(0.6) : Theme.borderStrong, lineWidth: 1)
                    )
                }
            }

            if let errorText {
                Text(errorText)
                    .font(.subheadline)
                    .foregroundStyle(Theme.danger)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }

            Toggle("Trust this device for 30 days", isOn: $rememberDevice)
                .font(.subheadline)
                .tint(Theme.accent)
                .disabled(isBusy)
                .accessibilityIdentifier("trust-this-device")
                .helpExplanation("Use this on your own device. Signing out or revoking the device removes its trust.")


            if hasTypedFactor {
                Button(action: submitFactor) {
                    HStack(spacing: 8) {
                        if isBusy {
                            ProgressView()
                                .controlSize(.small)
                                .tint(.white)
                        }
                        Text(isBusy ? "Verifying…" : "Verify")
                            .font(.subheadline.weight(.medium))
                    }
                    .frame(maxWidth: .infinity)
                    .frame(minHeight: Theme.hitMin)
                    .background(canSubmitFactor ? Theme.accent : Theme.accent.opacity(0.5))
                    .foregroundStyle(.white)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                }
                .disabled(!canSubmitFactor || isBusy)
            }

            if factorChallenge?.allowedFactors.contains("email") == true {
                Button(action: sendEmailCode) {
                    Label(
                        emailSent
                            ? (emailHint.map { "Resend code to \($0)" } ?? "Resend email code")
                            : (emailHint.map { "Send code to \($0)" } ?? "Send email code"),
                        systemImage: "envelope"
                    )
                    .font(.subheadline.weight(.medium))
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.plain)
                .foregroundStyle(Theme.accentHover)
                .disabled(isBusy)
            }

            if factorChallenge?.allowedFactors.contains("passkey") == true {
                Button(action: submitPasskey) {
                    Label(isBusy ? "Waiting for Passkey…" : "Use Passkey", systemImage: "person.badge.key.fill")
                        .font(.subheadline.weight(.medium))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.plain)
                .foregroundStyle(Theme.accentHover)
                .disabled(isBusy)
            }

            Button("Back to sign in") {
                factorChallenge = nil
                factorCode = ""
                emailHint = nil
                emailSent = false
                errorText = nil
            }
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Theme.accentHover)
            .frame(maxWidth: .infinity, minHeight: 44)
            .buttonStyle(.plain)
            .disabled(isBusy)
        }
        .padding(24)
        .background(Theme.bgSurface)
        .clipShape(RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous)
                .stroke(Theme.border, lineWidth: 1)
        )
        .onAppear {
            if hasCodeFactor {
                factorMethod = .code
            } else if hasPasswordFactor {
                factorMethod = .password
            }
            focusedField = hasTypedFactor ? .factor : nil
        }
    }

    private var factorHelpText: String {
        let factors = factorChallenge?.allowedFactors ?? []
        var parts: [String] = []
        if factors.contains("totp") { parts.append("authenticator app") }
        if factors.contains("recovery_code") { parts.append("backup code") }
        if factors.contains("email") {
            parts.append("email code")
        }
        if factors.contains("passkey") {
            parts.append("Passkey")
        }
        if factors.contains("password") {
            parts.append("password")
        }
        let joined: String
        switch parts.count {
        case 0, 1:
            joined = parts.first ?? "verification code"
        case 2:
            joined = "\(parts[0]) or \(parts[1])"
        default:
            joined = parts.dropLast().joined(separator: ", ") + ", or \(parts.last!)"
        }
        return "Verify with your \(joined)."
    }

    private var hasCodeFactor: Bool {
        let factors = factorChallenge?.allowedFactors ?? []
        return factors.contains("totp") || factors.contains("recovery_code") || factors.contains("email")
    }

    private var hasPasswordFactor: Bool {
        factorChallenge?.allowedFactors.contains("password") == true
    }

    private var hasTypedFactor: Bool {
        hasCodeFactor || hasPasswordFactor
    }

    private var factorPlaceholder: String {
        if factorChallenge?.allowedFactors.contains("email") == true {
            return "123456 or email code"
        }
        return "123456"
    }

    private func field(_ label: String, text: Binding<String>, placeholder: String, field: Field) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(Theme.textSecondary)
            TextField(placeholder, text: text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($focusedField, equals: field)
                .accessibilityLabel(label)
                .accessibilityIdentifier(field == .server ? "server-url-field" : "login-\(label.lowercased())-field")
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(Theme.bgRaised)
                .clipShape(RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: Theme.cornerRadius, style: .continuous)
                        .stroke(focusedField == field ? Theme.accentHover.opacity(0.6) : Theme.borderStrong, lineWidth: 1)
                )
        }
    }

    private var canSubmit: Bool {
        !server.trimmingCharacters(in: .whitespaces).isEmpty
            && !username.trimmingCharacters(in: .whitespaces).isEmpty
            && !password.isEmpty
    }

    private var canSubmitFactor: Bool {
        hasTypedFactor && (factorMethod == .password
            ? !factorCode.isEmpty
            : !factorCode.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    private var legalLinks: some View {
        HStack(spacing: 8) {
            Link("Privacy", destination: AppModel.privacyPolicyURL)
            Text("·").accessibilityHidden(true)
            Link("Support", destination: AppModel.supportURL)
        }
        .font(.caption)
        .foregroundStyle(Theme.textMuted)
    }

    private func submit() {
        guard canSubmit, !isBusy else { return }
        errorText = nil
        isBusy = true
        Task {
            defer { isBusy = false }
            do {
                if let challenge = try await app.login(server: server, login: username, password: password) {
                    factorChallenge = challenge
                    factorCode = ""
                    emailHint = nil
                    emailSent = false
                    focusedField = .factor
                }
            } catch {
                errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    private func submitFactor() {
        guard let challenge = factorChallenge, canSubmitFactor, !isBusy else { return }
        errorText = nil
        isBusy = true
        Task {
            defer { isBusy = false }
            do {
                try await app.completeTwoFactorLogin(
                    server: server,
                    transactionId: challenge.transactionId,
                    code: factorMethod == .password
                        ? factorCode
                        : factorCode.trimmingCharacters(in: .whitespacesAndNewlines),
                    method: factorMethod.rawValue,
                    rememberDevice: rememberDevice
                )
            } catch {
                errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    private func sendEmailCode() {
        guard let challenge = factorChallenge, !isBusy else { return }
        errorText = nil
        isBusy = true
        Task {
            defer { isBusy = false }
            do {
                guard let base = APIClient.normalizeBaseURL(server) else {
                    throw APIError.invalidBaseURL
                }
                let client = APIClient(baseURL: base, token: nil)
                let result = try await client.sendTwoFactorEmail(transactionId: challenge.transactionId)
                emailHint = result.emailHint
                emailSent = true
                factorMethod = .code
                focusedField = .factor
            } catch {
                errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    private func submitPasskey() {
        guard let challenge = factorChallenge, !isBusy else { return }
        errorText = nil
        isBusy = true
        Task {
            defer { isBusy = false }
            do {
                guard let base = APIClient.normalizeBaseURL(server) else {
                    throw APIError.invalidBaseURL
                }
                let client = APIClient(baseURL: base, token: nil)
                let options = try await client.passkeyFactorOptions(transactionId: challenge.transactionId)
                let rpId = options.rpId ?? options.publicKey.rpId ?? ""
                guard !rpId.isEmpty else { throw PasskeyError.invalidChallenge }
                let challengeData = try PasskeyCodec.decodeBase64URL(options.publicKey.challenge)
                let allowed = try (options.publicKey.allowCredentials ?? []).map {
                    try PasskeyCodec.decodeBase64URL($0.id)
                }
                let assertion = try await passkeyController.assert(
                    rpId: rpId,
                    challenge: challengeData,
                    allowedCredentialIds: allowed
                )
                let credential = PasskeyCodec.assertionCredentialJSON(assertion)
                try await app.completeTwoFactorPasskeyLogin(
                    server: server,
                    transactionId: challenge.transactionId,
                    credential: credential,
                    rememberDevice: rememberDevice
                )
            } catch PasskeyError.cancelled {
                // User dismissed Face ID / passkey sheet.
            } catch {
                errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    @MainActor
    private func loadAppleCapability() async {
        capabilityLoaded = false
        capabilityError = nil
        do {
            let (capabilities, challenge) = try await app.appleCapabilities(server: server)
            appleEnabled = capabilities.signInWithApple
            googleEnabled = capabilities.signInWithGoogle
            githubEnabled = capabilities.signInWithGitHub
            registrationEnabled = capabilities.selfServiceRegistration
            appleChallenge = challenge
            capabilityLoaded = true
        } catch {
            appleEnabled = false
            googleEnabled = false
            githubEnabled = false
            registrationEnabled = false
            appleChallenge = nil
            capabilityError = String(localized: "Couldn't check sign-in options. Tap to retry.")
            capabilityLoaded = true
        }
    }

    private func submitOAuth(provider: String) {
        guard !isBusy else { return }
        isBusy = true
        errorText = nil
        focusedField = nil
        Task {
            defer { isBusy = false }
            do {
                let authURL = try await app.startOAuth(
                    provider: provider,
                    server: server,
                    deviceName: UIDevice.current.name
                )
                let callback = try await oauthSession.authenticate(authorizationURL: authURL)
                if let factor = try await app.completeOAuth(server: server, callbackURL: callback) {
                    factorChallenge = factor
                    factorCode = ""
                    focusedField = .factor
                }
            } catch let oauthError as OAuthError {
                if case .cancelled = oauthError { return }
                errorText = oauthError.localizedDescription
            } catch {
                errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    private func submitApple() {
        guard !isBusy, let challenge = appleChallenge else { return }
        let request = ASAuthorizationAppleIDProvider().createRequest()
        request.requestedScopes = [.fullName, .email]
        request.nonce = SHA256.hash(data: Data(challenge.nonce.utf8)).map { String(format: "%02x", $0) }.joined()

        appleSignInCoordinator.completion = handleAppleCompletion
        appleSignInCoordinator.perform(request)
    }

    private func handleAppleCompletion(_ result: Result<ASAuthorization, Error>) {
        guard !isBusy else { return }
        switch result {
        case .failure(let error):
            if (error as? ASAuthorizationError)?.code != .canceled {
                errorText = error.localizedDescription
            }
            Task { await loadAppleCapability() }
        case .success(let authorization):
            guard let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
                  let challenge = appleChallenge,
                  let tokenData = credential.identityToken,
                  let codeData = credential.authorizationCode,
                  let identityToken = String(data: tokenData, encoding: .utf8),
                  let authorizationCode = String(data: codeData, encoding: .utf8)
            else {
                errorText = "Apple did not return usable credentials. Please try again."
                Task { await loadAppleCapability() }
                return
            }
            let payload = AppleAuthorizationPayload(
                challengeId: challenge.challengeId,
                identityToken: identityToken,
                authorizationCode: authorizationCode,
                givenName: credential.fullName?.givenName,
                familyName: credential.fullName?.familyName,
                inviteToken: nil
            )
            isBusy = true
            errorText = nil
            Task {
                defer { isBusy = false }
                do {
                    if let factor = try await app.loginWithApple(server: server, payload: payload) {
                        factorChallenge = factor
                        factorCode = ""
                        focusedField = .factor
                    }
                } catch {
                    errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
                    await loadAppleCapability()
                }
            }
        }
    }
}

@MainActor
private final class AppleSignInCoordinator: NSObject, ASAuthorizationControllerDelegate, ASAuthorizationControllerPresentationContextProviding {
    var completion: ((Result<ASAuthorization, Error>) -> Void)?
    private var controller: ASAuthorizationController?

    func perform(_ request: ASAuthorizationAppleIDRequest) {
        let controller = ASAuthorizationController(authorizationRequests: [request])
        controller.delegate = self
        controller.presentationContextProvider = self
        self.controller = controller
        controller.performRequests()
    }

    func authorizationController(controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization) {
        self.controller = nil
        completion?(.success(authorization))
    }

    func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
        self.controller = nil
        completion?(.failure(error))
    }

    func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        return scenes.flatMap(\.windows).first(where: \.isKeyWindow)
            ?? scenes.flatMap(\.windows).first
            ?? ASPresentationAnchor()
    }
}

import SwiftUI
import CoreImage.CIFilterBuiltins

struct BotOnboardingView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss

    let existingBots: [BotDto]
    var preselectedBot: BotDto? = nil
    var onChat: ((ChannelDto) -> Void)? = nil
    var onDone: () -> Void

    private struct Draft {
        var existingId = ""
        var username = ""
        var displayName = ""
        var agent: AgentType = .claude
        var created: [BotDto] = []
    }

    @State private var draft = Draft()
    @State private var destination: (bot: BotDto, mode: BotSetupMode, agent: AgentType)?
    @State private var creating = false
    @State private var error: String?
    @State private var discovery: ConnectorDiscoveryDto?

    private var bots: [BotDto] {
        let ids = Set(draft.created.map(\.botId))
        return draft.created + existingBots.filter { $0.canManage == true && !ids.contains($0.botId) }
    }

    private var selected: BotDto? {
        preselectedBot ?? bots.first { $0.botId == draft.existingId }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                if let api = app.api {
                    if let destination {
                        BotSetupPanel(api: api, bot: destination.bot, agent: destination.agent,
                                      mode: destination.mode, onChat: onChat) {
                            self.destination = nil
                        }
                    } else {
                        selection(api)
                    }
                } else {
                    CheersBanner(severity: .error, message: "Sign in again to connect a bot.")
                }
            }
            .background(Theme.bgApp)
            .navigationTitle("Connect an agent")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    if destination == nil { Button("Close") { dismiss() }.disabled(creating) }
                }
            }
            .interactiveDismissDisabled(creating)
        }
        .task {
            if let bot = preselectedBot, let agent = AgentType(rawValue: bot.bridgeProvider ?? "") {
                draft.agent = agent
            }
            discovery = try? await app.api?.connectorDiscovery()
        }
        .onDisappear(perform: onDone)
    }

    private func selection(_ api: APIClient) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            if preselectedBot == nil && !bots.isEmpty {
                Picker("Bot", selection: Binding(get: { draft.existingId }, set: { id in
                    draft.existingId = id
                    draft.agent = AgentType(rawValue: selected?.bridgeProvider ?? "") ?? .claude
                    error = nil
                })) {
                    Text("New bot").tag("")
                    ForEach(bots) { bot in Text("@\(bot.username ?? bot.name)").tag(bot.botId) }
                }
            }
            if let selected {
                Text("Connect @\(selected.username ?? selected.name)").font(.headline)
                Label("Pairing this computer places the previous active device on standby.",
                      systemImage: "info.circle").foregroundStyle(Theme.textSecondary)
            } else {
                field("Username", text: $draft.username, placeholder: "codex-main")
                field("Display name (optional)", text: $draft.displayName, placeholder: "Codex")
            }
            Picker("Agent", selection: $draft.agent) {
                ForEach(AgentType.allCases) { agent in Text(agent.label).tag(agent) }
            }
            .helpExplanation("Your computer needs \(draft.agent.adapterHint) installed.")
            if discovery?.isConfigured == false {
                Label("Ask your administrator to configure a public server address before pairing remotely.",
                      systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.warning)
            }
            if let error { CheersBanner(severity: .error, message: error) }
            Text("How will you connect your computer?").font(.headline)
            CheersButton(title: "Prepare agent instructions", systemImage: "sparkles", fullWidth: true) {
                connect(api, mode: .agent)
            }
            CheersButton(title: "Use a pairing code", systemImage: "qrcode", variant: .secondary, fullWidth: true) {
                connect(api, mode: .code)
            }
            if creating { ProgressView("Creating bot…") }
        }
        .disabled(creating)
        .font(.subheadline)
        .padding(16)
    }

    private func connect(_ api: APIClient, mode: BotSetupMode) {
        guard !creating else { return }
        error = nil
        if let selected { destination = (selected, mode, draft.agent); return }
        guard draft.existingId.isEmpty else { error = "Choose an available bot."; return }
        let username = draft.username.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !username.isEmpty else { error = "Username is required."; return }
        let name = draft.displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        let agent = draft.agent
        creating = true
        Task {
            defer { creating = false }
            do {
                let bot = try await api.createBot(username: username, displayName: name.isEmpty ? nil : name)
                draft.created.append(bot)
                draft.existingId = bot.botId
                draft.username = ""
                draft.displayName = ""
                destination = (bot, mode, agent)
            } catch { self.error = error.localizedDescription }
        }
    }

    private func field(_ label: String, text: Binding<String>, placeholder: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.caption).foregroundStyle(Theme.textSecondary)
            TextField(placeholder, text: text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel(label)
        }
    }
}

private struct BotSetupPanel: View {
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.dismiss) private var dismiss
    let api: APIClient
    let bot: BotDto
    let agent: AgentType
    let mode: BotSetupMode
    let onChat: ((ChannelDto) -> Void)?
    let back: () -> Void
    @State private var model = BotConnectionModel()
    @State private var setupMethod = "agent"
    @State private var terminalPlatform = "unix"
    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("@\(bot.username ?? bot.name) · \(agent.label)").font(.headline)
            pairingStatus
            if model.pairing?.progress.phase == .waiting {
                CheersButton(title: "Revoke code and go back", variant: .destructive) {
                    Task {
                        await model.revoke(api)
                        if model.pairing == nil { back() }
                    }
                }
            } else {
                CheersButton(title: "Back", systemImage: "chevron.left", variant: .plain, action: back)
            }
        }
        .font(.subheadline)
        .padding(16)
        .disabled(model.busy)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button("Close") { dismiss() }.disabled(model.busy)
            }
        }
        .interactiveDismissDisabled(model.busy)
        .task { if model.pairing == nil { await prepare() } }
        .task(id: scenePhase == .active ? model.pairing?.code.hostId : nil) {
            guard scenePhase == .active, let code = model.pairing?.code else { return }
            await model.watch(api, code: code)
        }
    }

    private func prepare() async {
        await model.prepare(api, botId: bot.botId, agent: agent, mode: mode)
    }

    @ViewBuilder private var pairingStatus: some View {
        if let error = model.error { CheersBanner(severity: .error, message: error) }
        if model.busy { ProgressView() }
        if let pairing = model.pairing {
            if pairing.progress.checkFailed {
                CheersBanner(severity: .error, message: "Can’t verify this device. Check your network. Retrying automatically…")
            } else {
                pairingPanel(pairing)
            }
        } else if !model.busy {
            retry
        }
    }

    private var retry: some View {
        CheersButton(title: "Get a new code") { Task { await prepare() } }
    }

    @ViewBuilder private func pairingPanel(_ pairing: BotConnectionModel.Pairing) -> some View {
        switch pairing.progress.phase {
        case .waiting:
            waitingPanel(pairing)
        case .expired, .unavailable:
            Text(pairing.progress.phase == .expired ? "This code expired." : "This pairing is no longer available.")
            retry
        case .connecting:
            Text("Code accepted. Waiting for the connector to start on your computer. Check the installation there if it stalls.")
        case .standby:
            Text("Paired on standby. Select this device as active to use it.")
        case .offline:
            Text("Device offline. Restart the connector on your computer to reconnect.")
        case .online:
            onlinePanel
        }
    }

    private func waitingPanel(_ pairing: BotConnectionModel.Pairing) -> some View {
        TimelineView(.explicit([Date.now, pairing.expires])) { context in
            if context.date < pairing.expires && Date.now < pairing.expires {
                sharePairing(pairing, now: context.date)
            } else {
                Text("Checking whether the code was used…")
            }
        }
    }

    @ViewBuilder private var onlinePanel: some View {
        Label("This device is connected.", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.online)
        if let onChat {
            CheersButton(title: "Start chat", fullWidth: true) {
                Task {
                    await model.perform {
                        let channel = try await api.createDM(botId: bot.botId)
                        dismiss()
                        onChat(channel)
                    }
                }
            }
        }
    }

    @ViewBuilder private func sharePairing(_ pairing: BotConnectionModel.Pairing, now: Date) -> some View {
        let code = pairing.code.pairingCode
        if let guidance = model.guidance {
            let prompt = guidance.promptTemplate.replacingOccurrences(of: guidance.pairingCodePlaceholder, with: code)
            Picker("Setup method", selection: $setupMethod) {
                Text("Agent").tag("agent")
                Text("Terminal").tag("terminal")
            }
            .pickerStyle(.segmented)
            if setupMethod == "agent" {
                Text("Send these instructions only to your own agent on the computer you want to connect.")
                share(prompt)
                DisclosureGroup("Review instructions") {
                    Text(prompt).font(.caption.monospaced()).textSelection(.enabled)
                }
            } else {
                Picker("Host system", selection: $terminalPlatform) {
                    Text("macOS / Linux").tag("unix")
                    Text("Windows").tag("windows")
                }
                .pickerStyle(.segmented)
                let url = terminalPlatform == "windows"
                    ? guidance.installUrl.replacingOccurrences(of: "/install.sh", with: "/install.ps1")
                    : guidance.installUrl
                let command = terminalPlatform == "windows"
                    ? "$env:CHEERS_PAIRING_CODE = '\(code)'; Invoke-RestMethod -Uri '\(url)' | Invoke-Expression"
                    : "CHEERS_PAIRING_CODE='\(code)' bash <(curl -fsSL '\(url)')"
                share(command)
                Text(command).font(.caption.monospaced()).textSelection(.enabled)
                    .padding(8).background(Theme.bgRaised)
            }
        } else {
            Text("In Cheers Desktop, open Fleet → + → Use pairing code.")
            if let image = qrImage(code) {
                Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                    .frame(maxWidth: 220).padding(12).background(.white)
                    .frame(maxWidth: .infinity).accessibilityLabel("Pairing QR code")
            }
            share(code)
            DisclosureGroup("Show text code") {
                Text(verbatim: code).font(.caption.monospaced()).textSelection(.enabled)
            }
        }
        actionLayout {
            Text("Code expires in")
            Text(timerInterval: now...pairing.expires, countsDown: true).monospacedDigit()
        }
        Text("After sharing, you can close this screen and check progress in Fleet → Registered hosts.")
            .foregroundStyle(Theme.textSecondary)
    }

    private var actionLayout: AnyLayout {
        typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) : AnyLayout(HStackLayout())
    }

    private func share(_ value: String) -> some View {
        actionLayout {
            ShareLink(item: value) {
                Label("Share", systemImage: "square.and.arrow.up").frame(minHeight: Theme.hitMin)
            }
            .buttonStyle(.borderedProminent)
            CheersButton(title: "Copy", systemImage: "doc.on.doc", variant: .plain) {
                UIPasteboard.general.string = value
            }
        }
    }

    private func qrImage(_ text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        // Scale the one-pixel modules before rasterizing to preserve sharp edges.
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cg = CIContext().createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cg)
    }
}

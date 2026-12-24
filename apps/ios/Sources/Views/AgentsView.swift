import SwiftUI
import UIKit

/// Fleet — bot roster + create/manage. Approvals live in Activity
/// (`docs/arch/CLIENT_NAV_IA.md` §5); this screen deep-links when any are pending.
struct FleetView: View {
    @Environment(AppModel.self) private var app
    @Environment(ShellModel.self) private var shell
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    var activity: ActivityModel
    @State private var model = AgentsModel()
    private enum Sheet: Identifiable {
        case onboarding
        case bot(BotDto)
        case host(FleetHostDto)

        var id: String {
            switch self {
            case .onboarding: "onboarding"
            case .bot(let bot): "bot-\(bot.botId)"
            case .host(let host): "host-\(host.hostId)"
            }
        }
    }

    @State private var sheet: Sheet?
    @State private var searchText = ""
    @State private var searchPresented = false
    private enum Detail: Hashable {
        case bot(String), host(String), audit(String)
    }

    @State private var expanded: Set<Detail> = []

    private func toggle(_ detail: Detail) {
        withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.2)) {
            expanded.formSymmetricDifference([detail])
        }
    }

    private var query: String { searchText.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var filteredBots: [BotDto] {
        let source = model.bots
        let query = self.query
        guard !query.isEmpty else { return source }
        return source.filter { bot in
            FleetSearch.matches(query, name: bot.name, username: bot.username, status: bot.statusText)
        }
    }

    private var filteredHosts: [FleetHostDto] {
        var source: [FleetHostDto] = []
        var indexByHost: [String: Int] = [:]
        for binding in model.hosts {
            if let index = indexByHost[binding.hostId] {
                if !source[index].online && binding.online { source[index] = binding }
            } else {
                indexByHost[binding.hostId] = source.count
                source.append(binding)
            }
        }
        let query = self.query
        guard !query.isEmpty else { return source }
        return source.filter { host in
            model.hosts.filter { $0.hostId == host.hostId }.contains { binding in
                binding.botName.localizedCaseInsensitiveContains(query)
                    || binding.deviceName.localizedCaseInsensitiveContains(query)
                    || binding.agentType.localizedCaseInsensitiveContains(query)
            }
        }
    }

    private var filteredAuditEvents: [FleetAuditEventDto] {
        let source = model.auditEvents
        let query = self.query
        guard !query.isEmpty else { return source }
        return source.filter { event in
            event.eventType.localizedCaseInsensitiveContains(query)
                || event.source.localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        let bots = filteredBots
        let hosts = filteredHosts
        let events = filteredAuditEvents
        List {
            if activity.pending.count > 0 {
                Section {
                    Button { shell.push(.activity) } label: {
                        CheersOperationsItem(row: CheersItemRow(
                            title: "\(activity.pending.count) waiting on you",
                            subtitle: "Review in Activity",
                            leading: AnyView(Image(systemName: "shield.lefthalf.filled").foregroundStyle(Theme.warning)),
                            criticalStatus: AnyView(Text("\(activity.pending.count)").font(.caption2.bold()).foregroundStyle(Theme.warning)),
                            trailing: AnyView(Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(Theme.textFaint))
                        ))
                    }
                    .buttonStyle(.plain)
                }
            }

            if let message = model.errorMessage {
                Section {
                    Text(message).foregroundStyle(Theme.danger)
                    CheersContentActionButton(action: .retry) {
                        Task { await model.load() }
                    }
                }
            }

            if model.isLoading && model.bots.isEmpty {
                ProgressView("Loading fleet…").frame(maxWidth: .infinity)
            } else if !query.isEmpty && bots.isEmpty && hosts.isEmpty && events.isEmpty {
                if model.errorMessage == nil {
                    ContentUnavailableView.search(text: query)
                    CheersButton(title: "Clear search", variant: .plain) { searchText = "" }
                }
            } else {
                if model.bots.isEmpty && query.isEmpty && model.errorMessage == nil {
                    Text("Use + to connect a bot, then finish setup on the computer running your agent.")
                        .foregroundStyle(Theme.textSecondary)
                }
                fleetSection("Bots", items: bots, limit: 5, row: expandableBotCard)
                fleetSection("Registered hosts", items: hosts, limit: 3, row: hostRow)
                fleetSection("Audit timeline", items: events, limit: 3, row: auditRow)
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle("Fleet")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await model.load(); await activity.loadInvites() }
        .modifier(OptionalListSearch(query: $searchText, isPresented: $searchPresented, prompt: "Search fleet"))
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Connect bot", systemImage: "plus") {
                    sheet = .onboarding
                }
                .labelStyle(.iconOnly)

                Button("Search", systemImage: "magnifyingglass") {
                    searchPresented = true
                }
                .labelStyle(.iconOnly)
            }
        }
        .task {
            model.attach(app)
            await model.loadIfNeeded()
        }
        .sheet(item: $sheet) { destination in
            switch destination {
            case .onboarding:
                BotOnboardingView(existingBots: model.bots, onChat: { shell.openChat($0) }) {
                    Task { await model.load() }
                }
            case .bot(let bot):
                BotDetailView(bot: bot) { Task { await model.load() } }
            case .host(let host):
                HostDetailView(
                    host: host,
                    bindings: model.hosts.filter { $0.hostId == host.hostId },
                    bots: model.bots,
                    linkedBot: model.bots.first { $0.botId == host.botId },
                    onManageBot: { sheet = .bot($0) },
                    onOpenChannel: { channel in
                        sheet = nil
                        shell.openChat(channel)
                    }
                )
            }
        }
    }

    /// Search shows every match. Only offer a drill-down when the preview hides rows.
    @ViewBuilder
    private func fleetSection<Item: Identifiable, Row: View>(
        _ title: String, items: [Item], limit: Int, row: @escaping (Item) -> Row
    ) -> some View {
        if !items.isEmpty {
            let truncated = query.isEmpty && items.count > limit
            Section {
                ForEach(items.prefix(truncated ? limit : items.count), content: row)
            } header: {
                if truncated {
                    NavigationLink {
                        List(items, rowContent: row)
                            .listStyle(.insetGrouped)
                            .navigationTitle(title)
                            .navigationBarTitleDisplayMode(.inline)
                    } label: {
                        HStack {
                            Text(title)
                            Spacer()
                            Text("See all (\(items.count))")
                            Image(systemName: "chevron.right")
                        }
                        .frame(minHeight: Theme.hitMin)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                } else {
                    Text(title)
                }
            }
            .textCase(nil)
        }
    }

    private func expandableBotCard(_ bot: BotDto) -> some View {
        let isExpanded = expanded.contains(.bot(bot.botId))
        let hosts = model.hosts.filter { $0.botId == bot.botId && $0.revokedAt == nil }
        return VStack(alignment: .leading, spacing: 6) {
            Button {
                sheet = .bot(bot)
            } label: {
                HStack(alignment: .top, spacing: 14) {
                    AvatarView(
                        seedId: bot.botId,
                        name: bot.name,
                        size: 44,
                        imageURL: app.resolveServerResourceURL(bot.avatarUrl)
                    )
                    .padding(.top, 2)

                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text(bot.name)
                                .font(.body.weight(.semibold))
                                .foregroundStyle(Theme.textPrimary)
                            if let username = bot.username, bot.name != username {
                                Text("@\(username)")
                                    .font(.caption)
                                    .foregroundStyle(Theme.textSecondary)
                            }
                            Spacer()
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(Theme.textFaint)
                        }

                        Text(statusLine(bot))
                            .font(.subheadline)
                            .foregroundStyle(bot.online ? Theme.online : Theme.textSecondary)

                        if isExpanded {
                            VStack(alignment: .leading, spacing: 4) {
                                if let desc = bot.description, !desc.isEmpty {
                                    Text(desc)
                                        .font(.caption)
                                        .foregroundStyle(Theme.textSecondary)
                                }
                                if let provider = bot.bridgeProvider, !provider.isEmpty {
                                    Text("Adapter: \(provider)")
                                        .font(.caption)
                                        .foregroundStyle(Theme.textMuted)
                                }
                                ForEach(hosts) { host in
                                    Text("Host: \(host.deviceName) · MCP \(host.mcpConnectionState.replacingOccurrences(of: "_", with: " "))")
                                        .font(.caption)
                                        .foregroundStyle(Theme.textMuted)
                                }
                            }
                            .padding(.top, 2)
                        }
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)

            Button {
                toggle(.bot(bot.botId))
            } label: {
                Text(isExpanded ? "Hide details" : "Show details")
                    .frame(minHeight: Theme.hitMin)
                    .contentShape(Rectangle())
            }
            .font(.subheadline)
            .foregroundStyle(Theme.accent)
            .buttonStyle(.borderless)
            .padding(.leading, 58)
        }
        .padding(.vertical, 4)
        .contextMenu {
            Button {
                sheet = .bot(bot)
            } label: {
                Label("Manage", systemImage: "slider.horizontal.3")
            }
            Button {
                toggle(.bot(bot.botId))
            } label: {
                Label(isExpanded ? "Hide details" : "Show details", systemImage: isExpanded ? "chevron.up" : "chevron.down")
            }
        }
    }

    private func hostRow(_ host: FleetHostDto) -> some View {
        let isExpanded = expanded.contains(.host(host.hostId))
        let linkedBot = model.bots.first(where: { $0.botId == host.botId })
        let agentCount = model.hosts.filter { $0.hostId == host.hostId }.count
        return VStack(alignment: .leading, spacing: 6) {
            Button {
                sheet = .host(host)
            } label: {
                HStack(alignment: .top, spacing: 14) {
                    Image(systemName: "laptopcomputer")
                        .font(.title3)
                        .foregroundStyle(host.online ? Theme.online : Theme.textSecondary)
                        .frame(width: 44, height: 44)
                        .background(Theme.bgRaised, in: Circle())

                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text(host.deviceName)
                                .font(.body.weight(.semibold))
                                .foregroundStyle(Theme.textPrimary)
                            Spacer()
                            Text(host.connectionLabel)
                                .font(.caption)
                                .foregroundStyle(host.online ? Theme.online : Theme.textSecondary)
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(Theme.textFaint)
                        }

                        Text(agentCount > 1 ? "\(host.botName) · \(agentCount - 1) more agents" : "\(host.botName) · \(host.agentType)")
                            .font(.subheadline)
                            .foregroundStyle(Theme.textSecondary)

                        if isExpanded {
                            VStack(alignment: .leading, spacing: 4) {
                                Text("MCP: \(host.mcpConnectionState.replacingOccurrences(of: "_", with: " "))")
                                    .font(.caption)
                                    .foregroundStyle(Theme.textMuted)
                                if let ver = host.connectorVersion, !ver.isEmpty {
                                    Text("Connector: v\(ver)")
                                        .font(.caption)
                                        .foregroundStyle(Theme.textMuted)
                                }
                                if let seen = host.lastSeenAt, !seen.isEmpty {
                                    Text("Last seen: \(seen)")
                                        .font(.caption)
                                        .foregroundStyle(Theme.textMuted)
                                }
                            }
                            .padding(.top, 2)
                        }
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)

            Button {
                toggle(.host(host.hostId))
            } label: {
                Text(isExpanded ? "Hide details" : "Show details")
                    .frame(minHeight: Theme.hitMin)
                    .contentShape(Rectangle())
            }
            .font(.subheadline)
            .foregroundStyle(Theme.accent)
            .buttonStyle(.borderless)
            .padding(.leading, 58)
        }
        .padding(.vertical, 4)
        .contextMenu {
            if let linkedBot {
                Button {
                    sheet = .bot(linkedBot)
                } label: {
                    Label("Manage Bot", systemImage: "slider.horizontal.3")
                }
            }
            Button {
                toggle(.host(host.hostId))
            } label: {
                Label(isExpanded ? "Hide details" : "Show details", systemImage: isExpanded ? "chevron.up" : "chevron.down")
            }
        }
    }

    private func auditRow(_ event: FleetAuditEventDto) -> some View {
        let isExpanded = expanded.contains(.audit(event.id))
        let headline = event.eventType.replacingOccurrences(of: ".", with: " · ").replacingOccurrences(of: "_", with: " ")
        return Button {
            toggle(.audit(event.id))
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                CheersOperationsItem(row: CheersItemRow(
                    title: headline,
                    subtitle: event.createdAt,
                    leading: AnyView(Image(systemName: "clock.arrow.circlepath").foregroundStyle(Theme.textSecondary)),
                    status: AnyView(Text(event.source.capitalized).font(.caption).foregroundStyle(Theme.textSecondary))
                ))
                if isExpanded {
                    VStack(alignment: .leading, spacing: 2) {
                        if let botId = event.botId {
                            Text("Bot ID: \(botId)")
                                .font(.caption2.monospaced())
                                .foregroundStyle(Theme.textMuted)
                        }
                        if let hostId = event.hostId {
                            Text("Host ID: \(hostId)")
                                .font(.caption2.monospaced())
                                .foregroundStyle(Theme.textMuted)
                        }
                    }
                    .padding(.leading, 34)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button {
                UIPasteboard.general.string = "\(headline) (\(event.createdAt))"
            } label: {
                Label("Copy Event", systemImage: "doc.on.doc")
            }
        }
    }

    private func statusLine(_ bot: BotDto) -> String {
        if bot.isDisabled == true { return "Disabled" }
        let connection = bot.online ? "Online" : "Offline"
        guard let text = bot.statusText, !text.isEmpty else { return connection }
        let status = [bot.statusEmoji, text].compactMap { $0 }.joined(separator: " ")
        return "\(connection) · \(status)"
    }
}

extension FleetHostDto {
    var connectionLabel: String {
        if revokedAt != nil { return "Revoked" }
        if online { return "Online" }
        return status == "active" ? "Not connected" : status.capitalized
    }
}

private struct HostDetailView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var scenePhase
    @State private var progress = PairingPhase.Progress()
    let host: FleetHostDto
    let bindings: [FleetHostDto]
    let bots: [BotDto]
    let linkedBot: BotDto?
    let onManageBot: (BotDto) -> Void
    let onOpenChannel: (ChannelDto) -> Void

    private var tracksPairing: Bool {
        host.status == "pending" && host.revokedAt == nil && linkedBot?.canManage == true
    }

    private var status: String {
        guard tracksPairing else {
            return host.connectionLabel
        }
        if progress.checkFailed { return "Can’t verify this device. Retrying…" }
        switch progress.phase {
        case .waiting: return "Waiting for pairing"
        case .online: return "Online"
        case .standby: return "Standby"
        case .offline: return "Offline"
        case .connecting: return "Connecting"
        case .expired, .unavailable: return "Pairing unavailable"
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 14) {
                        Image(systemName: "laptopcomputer")
                            .font(.title2)
                            .foregroundStyle((tracksPairing ? !progress.checkFailed && progress.phase == .online : host.online) ? Theme.online : Theme.textSecondary)
                            .frame(width: 48, height: 48)
                            .background(Theme.bgRaised, in: Circle())
                        VStack(alignment: .leading, spacing: 3) {
                            Text(host.deviceName)
                                .font(.body.weight(.semibold))
                            Text(status)
                                .font(.subheadline)
                                .foregroundStyle((tracksPairing ? !progress.checkFailed && progress.phase == .online : host.online) ? Theme.online : Theme.textSecondary)
                        }
                    }
                    .padding(.vertical, 4)
                }

                if tracksPairing && progress.phase == .waiting {
                    Text("Finish setup with the original code on your computer. If it expired, open the bot below to pair again.")
                }

                Section("Connection") {
                    if let linkedBot {
                        Button {
                            onManageBot(linkedBot)
                        } label: {
                            LabeledContent {
                                HStack(spacing: 8) {
                                    AvatarView(
                                        seedId: linkedBot.botId,
                                        name: linkedBot.name,
                                        size: 24,
                                        imageURL: app.resolveServerResourceURL(linkedBot.avatarUrl)
                                    )
                                    Text(linkedBot.name)
                                        .foregroundStyle(Theme.textSecondary)
                                    Image(systemName: "chevron.right")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(Theme.textFaint)
                                }
                            } label: {
                                Text("Bot")
                                    .foregroundStyle(Theme.textPrimary)
                            }
                        }
                        .accessibilityHint("Opens bot management")
                    } else {
                        LabeledContent("Bot") {
                            HStack(spacing: 8) {
                                AvatarView(
                                    seedId: host.botId,
                                    name: host.botName,
                                    size: 24,
                                    imageURL: nil
                                )
                                Text(host.botName)
                            }
                        }
                    }
                    LabeledContent("Agent type", value: host.agentType)
                    LabeledContent("MCP state", value: host.mcpConnectionState.replacingOccurrences(of: "_", with: " "))
                    if let version = host.connectorVersion, !version.isEmpty {
                        LabeledContent("Connector", value: "v\(version)")
                    }
                    if let lastSeen = host.lastSeenAt, !lastSeen.isEmpty {
                        LabeledContent("Last seen", value: lastSeen)
                    }
                    LabeledContent {
                        Text(host.hostId)
                            .font(.caption.monospaced())
                            .foregroundStyle(Theme.textSecondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    } label: {
                        Text("Host ID")
                    }
                }

                if bindings.count > 1 {
                    Section("Other agents") {
                        ForEach(bindings.filter { $0.botId != host.botId }, id: \.botId) { binding in
                            if let bot = bots.first(where: { $0.botId == binding.botId }) {
                                Button { onManageBot(bot) } label: {
                                    Label(bot.name, systemImage: "cpu")
                                }
                            } else {
                                LabeledContent(binding.botName, value: binding.agentType)
                            }
                        }
                    }
                }

                Section("Sessions") {
                    NavigationLink {
                        HostSessionsView(host: host, onOpenChannel: onOpenChannel)
                    } label: {
                        Label("Browse agent sessions", systemImage: "bubble.left.and.bubble.right")
                    }
                }
            }
            .task(id: scenePhase) {
                guard tracksPairing, scenePhase == .active, let api = app.api else { return }
                await PairingPhase.monitor(api, botId: host.botId, hostId: host.hostId, expires: nil, initial: progress) {
                    progress = $0
                }
            }
            .navigationTitle(host.deviceName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    CheersContentActionButton(action: .dismiss) { dismiss() }
                }
            }
        }
    }

}

private struct HostSessionsView: View {
    private struct Entry: Identifiable, Hashable {
        let botId: String
        let botName: String
        let bindingId: String
        let session: HostSessionDto
        var id: String { "\(botId):\(session.sessionId)" }
    }

    @Environment(AppModel.self) private var app
    @Environment(ShellModel.self) private var shell
    let host: FleetHostDto
    let onOpenChannel: (ChannelDto) -> Void

    @State private var ownedHost: OwnedHostDto?
    @State private var sessions: [Entry] = []
    @State private var cursors: [String: String] = [:]
    @State private var loading = false
    @State private var errorText: String?
    @State private var selected: Entry?
    @State private var showWorkspace = false
    @State private var workspaceName = ""
    @State private var workspace: WorkspaceDto?
    @State private var channel: ChannelDto?
    @State private var imported: Set<String> = []
    @State private var pendingChannels: [String: ChannelDto] = [:]
    @State private var joinedChannels: Set<String> = []
    @State private var attachedSessions: [String: String] = [:]
    @State private var saving = false

    var body: some View {
        List {
            if let errorText {
                Section { CheersBanner(severity: .error, message: errorText) }
            }
            if loading && sessions.isEmpty {
                ProgressView("Loading sessions…").frame(maxWidth: .infinity)
            } else if sessions.isEmpty && errorText == nil {
                ContentUnavailableView("No sessions", systemImage: "bubble.left.and.bubble.right")
            }
            Section("Agent sessions") {
                ForEach(sessions) { entry in
                    Button { selected = entry } label: {
                        CheersOperationsItem(row: CheersItemRow(
                            title: entry.session.title.flatMap { $0.isEmpty ? nil : $0 } ?? entry.session.sessionId,
                            subtitle: entry.session.cwd,
                            metadata: entry.botName,
                            explicitLevel: .max,
                            leading: AnyView(Image(systemName: "bubble.left.and.bubble.right")),
                            criticalStatus: entry.session.cwdAllowed ? nil : AnyView(Image(systemName: "folder.badge.questionmark").foregroundStyle(Theme.warning)),
                            trailing: AnyView(Image(systemName: "chevron.right").foregroundStyle(Theme.textFaint))
                        ))
                    }
                    .buttonStyle(.plain)
                }
                if !cursors.isEmpty {
                    Button(loading ? "Loading…" : "Load more") { Task { await loadPage() } }
                        .disabled(loading)
                }
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle("Sessions")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button("Create workspace", systemImage: "plus") {
                    workspaceName = host.deviceName
                    showWorkspace = true
                }
                .disabled(ownedHost == nil)
            }
        }
        .task { await loadInitial() }
        .refreshable { await loadInitial() }
        .navigationDestination(item: $selected) { entry in
            let session = entry.session
            Form {
                    Section("Session") {
                        LabeledContent("Agent", value: entry.botName)
                        LabeledContent("Folder", value: session.cwd)
                        if let updated = TimeFormat.parse(session.updatedAt) {
                            LabeledContent("Updated", value: updated.formatted(date: .abbreviated, time: .shortened))
                        }
                        LabeledContent("Status", value: session.alreadyAttached ? "Attached" : session.cwdAllowed ? "Ready" : "Folder unavailable")
                    }
                    if session.cwdAllowed && !session.alreadyAttached {
                        Section {
                            Button("Open as channel", systemImage: "arrow.up.right.square") {
                                Task { await openAsChannel(entry) }
                            }
                            .disabled(saving)
                        }
                    } else if !session.cwdAllowed && session.cwdError == "cwd is outside local allowed workspace roots" {
                        Section("Folder access") {
                            Text("Run on the host computer")
                                .foregroundStyle(Theme.textSecondary)
                            commandRow("macOS / Linux", command: unixCommand(bindingId: entry.bindingId, path: session.cwd))
                            commandRow("Windows PowerShell", command: windowsCommand(bindingId: entry.bindingId, path: session.cwd))
                        }
                    } else if let reason = session.cwdError {
                        Section("Folder access") { Text(reason).foregroundStyle(Theme.warning) }
                    }
                    if let errorText {
                        Section { CheersBanner(severity: .error, message: errorText) }
                    }
            }
            .navigationTitle(session.title ?? "Session")
            .navigationBarTitleDisplayMode(.inline)
        }
        .sheet(isPresented: $showWorkspace) {
            NavigationStack {
                Form {
                    Section("Workspace") {
                        TextField("Name", text: $workspaceName)
                            .disabled(workspace != nil)
                    }
                    Section("Import") {
                        Text("Available sessions from every bot on this host will be added to a private Sessions channel.")
                            .foregroundStyle(Theme.textSecondary)
                    }
                    if let errorText { Section { CheersBanner(severity: .error, message: errorText) } }
                }
                .navigationTitle("Create workspace")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { showWorkspace = false } }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(workspace == nil ? "Create" : "Retry import") { Task { await createWorkspaceFromHost() } }
                            .disabled(saving || workspaceName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
            }
        }
    }

    private func commandRow(_ title: String, command: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.subheadline.weight(.semibold))
            Text(command).font(.caption.monospaced()).textSelection(.enabled)
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.bgRaised)
            Button("Copy command", systemImage: "doc.on.doc") { UIPasteboard.general.string = command }
        }
    }

    private func unixCommand(bindingId: String, path: String) -> String {
        let quote = { (value: String) in "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'" }
        return "\"$(command -v cce-acp-connector || printf '%s' \"$HOME/.cheers/bin/cce-acp-connector\")\" allow-root --binding-id \(quote(bindingId)) --path \(quote(path))"
    }

    private func windowsCommand(bindingId: String, path: String) -> String {
        let quote = { (value: String) in "'" + value.replacingOccurrences(of: "'", with: "''") + "'" }
        return "$connector = (Get-Command cce-acp-connector.exe -ErrorAction SilentlyContinue).Source; if (-not $connector) { $connector = Join-Path $env:USERPROFILE '.cheers\\bin\\cce-acp-connector.exe' }; & $connector allow-root --binding-id \(quote(bindingId)) --path \(quote(path))"
    }

    private func loadInitial() async {
        guard let api = app.api else { return }
        loading = true
        defer { loading = false }
        do {
            let hosts = try await api.listOwnedHosts()
            ownedHost = hosts.first { $0.hostId == host.hostId }
            guard let ownedHost else {
                throw NSError(domain: "Cheers.HostSessions", code: 2,
                    userInfo: [NSLocalizedDescriptionKey: "This host is not available in your account"])
            }
            var found: [Entry] = []
            var nextCursors: [String: String] = [:]
            for binding in ownedHost.bindings {
                let page = try await api.listHostSessions(botId: binding.botId)
                found.append(contentsOf: page.sessions.map {
                    Entry(botId: binding.botId, botName: binding.displayName ?? host.botName,
                        bindingId: binding.bindingId, session: $0)
                })
                nextCursors[binding.botId] = page.nextCursor
            }
            sessions = found
            cursors = nextCursors
            errorText = nil
        } catch { errorText = error.localizedDescription }
    }

    private func loadPage() async {
        guard let api = app.api, let ownedHost, !cursors.isEmpty, !loading else { return }
        loading = true
        defer { loading = false }
        do {
            for binding in ownedHost.bindings {
                guard let next = cursors[binding.botId] else { continue }
                let page = try await api.listHostSessions(botId: binding.botId, cursor: next)
                let seen = Set(sessions.map(\.id))
                sessions.append(contentsOf: page.sessions.map {
                    Entry(botId: binding.botId, botName: binding.displayName ?? host.botName,
                        bindingId: binding.bindingId, session: $0)
                }.filter { !seen.contains($0.id) })
                cursors[binding.botId] = page.nextCursor
            }
            errorText = nil
        } catch { errorText = error.localizedDescription }
    }

    private func openAsChannel(_ entry: Entry) async {
        guard let api = app.api, !saving else { return }
        saving = true
        defer { saving = false }
        do {
            let session = entry.session
            let personal = try await api.personalWorkspace()
            let name = session.title?.trimmingCharacters(in: .whitespacesAndNewlines)
            let key = entry.id
            let created: ChannelDto
            if let pending = pendingChannels[key] { created = pending }
            else {
                created = try await api.createChannel(workspaceId: personal.workspaceId,
                    name: name.flatMap { $0.isEmpty ? nil : $0 } ?? "Agent session", isPrivate: true, purpose: nil)
                pendingChannels[key] = created
            }
            if !joinedChannels.contains(key) {
                let joined = try await api.addMember(channelId: created.channelId, memberId: entry.botId, memberType: "bot")
                guard joined.status == "active" else { throw APIError.unauthorized }
                joinedChannels.insert(key)
            }
            let attachedId: String
            if let existing = attachedSessions[key] { attachedId = existing }
            else {
                attachedId = try await api.attachHostSession(channelId: created.channelId,
                    botId: entry.botId, reference: session.sessionId).sessionId
                attachedSessions[key] = attachedId
            }
            try await api.setPrimarySession(channelId: created.channelId, botId: entry.botId, sessionId: attachedId)
            try await api.setCodeExecutionTarget(channelId: created.channelId, botId: entry.botId, hostId: host.hostId)
            selected = nil
            onOpenChannel(created)
        } catch { errorText = error.localizedDescription }
    }

    private func createWorkspaceFromHost() async {
        guard let api = app.api, let ownedHost, !saving else { return }
        saving = true
        defer { saving = false }
        do {
            var discovered: [(String, HostSessionDto)] = []
            for binding in ownedHost.bindings {
                var next: String?
                var visited = Set<String>()
                repeat {
                    let page = try await api.listHostSessions(botId: binding.botId, cursor: next)
                    discovered.append(contentsOf: page.sessions.map { (binding.botId, $0) })
                    next = page.nextCursor
                    if let next, !visited.insert(next).inserted {
                        throw NSError(domain: "Cheers.HostSessions", code: 1,
                            userInfo: [NSLocalizedDescriptionKey: "Agent returned a repeated session cursor"])
                    }
                } while next != nil
            }
            let ws: WorkspaceDto
            if let workspace { ws = workspace }
            else { ws = try await api.createWorkspace(name: workspaceName.trimmingCharacters(in: .whitespacesAndNewlines)) }
            workspace = ws
            for binding in ownedHost.bindings {
                try await api.addWorkspaceMember(workspaceId: ws.workspaceId, memberId: binding.botId, memberType: "bot", role: "member")
            }
            let ch: ChannelDto
            if let channel { ch = channel }
            else { ch = try await api.createChannel(workspaceId: ws.workspaceId, name: "Sessions", isPrivate: true, purpose: nil) }
            channel = ch
            for binding in ownedHost.bindings {
                let joined = try await api.addMember(channelId: ch.channelId, memberId: binding.botId, memberType: "bot")
                guard joined.status == "active" else { throw APIError.unauthorized }
            }
            for (botId, session) in discovered where session.cwdAllowed && !session.alreadyAttached {
                let key = "\(botId):\(session.sessionId)"
                if imported.contains(key) { continue }
                _ = try await api.attachHostSession(channelId: ch.channelId, botId: botId, reference: session.sessionId)
                imported.insert(key)
            }
            await shell.loadWorkspaces()
            shell.selectWorkspace(ws.workspaceId)
            showWorkspace = false
            onOpenChannel(ch)
        } catch { errorText = error.localizedDescription }
    }
}


enum FleetSearch {
    static func matches(_ query: String, name: String, username: String?, status: String?) -> Bool {
        [name, username.map { "@\($0)" }, status].contains { $0?.localizedCaseInsensitiveContains(query) == true }
    }
}

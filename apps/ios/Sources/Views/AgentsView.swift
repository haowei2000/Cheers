import SwiftUI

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
        let source = model.hosts
        let query = self.query
        guard !query.isEmpty else { return source }
        return source.filter { host in
            host.botName.localizedCaseInsensitiveContains(query)
                || host.deviceName.localizedCaseInsensitiveContains(query)
                || host.agentType.localizedCaseInsensitiveContains(query)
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
                    linkedBot: model.bots.first { $0.botId == host.botId },
                    onManageBot: { sheet = .bot($0) }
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

                        Text("\(host.botName) · \(host.agentType)")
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
    let linkedBot: BotDto?
    let onManageBot: (BotDto) -> Void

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


enum FleetSearch {
    static func matches(_ query: String, name: String, username: String?, status: String?) -> Bool {
        [name, username.map { "@\($0)" }, status].contains { $0?.localizedCaseInsensitiveContains(query) == true }
    }
}

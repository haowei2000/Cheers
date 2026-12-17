import SwiftUI

/// Fleet — bot roster + create/manage. Approvals live in Activity
/// (`docs/arch/CLIENT_NAV_IA.md` §5); this screen deep-links when any are pending.
struct FleetView: View {
    @Environment(AppModel.self) private var app
    @Environment(ShellModel.self) private var shell
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    var activity: ActivityModel
    @State private var model = AgentsModel()
    @State private var showOnboarding = false
    @State private var selectedBot: BotDto?
    @State private var selectedHost: FleetHostDto?
    @State private var searchText = ""
    @State private var searchPresented = false
    @State private var expandedBotIds: Set<String> = []
    @State private var expandedHostIds: Set<String> = []
    @State private var expandedAuditIds: Set<String> = []

    private func animateToggle(_ update: () -> Void) {
        if reduceMotion {
            update()
        } else {
            withAnimation(.easeInOut(duration: 0.2), update)
        }
    }

    private var filteredBots: [BotDto] {
        let source = effectiveBots
        guard !searchText.isEmpty else { return source }
        return source.filter { bot in
            bot.name.localizedCaseInsensitiveContains(searchText)
                || (bot.statusText?.localizedCaseInsensitiveContains(searchText) ?? false)
        }
    }

    private var filteredHosts: [FleetHostDto] {
        let source = effectiveHosts
        guard !searchText.isEmpty else { return source }
        return source.filter { host in
            host.botName.localizedCaseInsensitiveContains(searchText)
                || host.deviceName.localizedCaseInsensitiveContains(searchText)
                || host.agentType.localizedCaseInsensitiveContains(searchText)
        }
    }

    private var filteredAuditEvents: [FleetAuditEventDto] {
        let source = effectiveAuditEvents
        guard !searchText.isEmpty else { return source }
        return source.filter { event in
            event.eventType.localizedCaseInsensitiveContains(searchText)
                || event.source.localizedCaseInsensitiveContains(searchText)
        }
    }

    private var effectiveBots: [BotDto] { model.bots }
    private var effectiveHosts: [FleetHostDto] { model.hosts }
    private var effectiveAuditEvents: [FleetAuditEventDto] { model.auditEvents }

    var body: some View {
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

            if !searchText.isEmpty && filteredBots.isEmpty && filteredHosts.isEmpty && filteredAuditEvents.isEmpty {
                ContentUnavailableView.search(text: searchText)
            } else {
                Section {
                    botList(Array(filteredBots.prefix(5)))
                } header: {
                    sectionDrillHeader("Bots") {
                        List {
                            botList(filteredBots)
                        }
                        .listStyle(.insetGrouped)
                        .navigationTitle("Bots")
                        .navigationBarTitleDisplayMode(.inline)
                    }
                }

                Section {
                    if filteredHosts.isEmpty {
                        Text(effectiveHosts.isEmpty ? "No hosts registered" : "No matching hosts")
                            .font(.subheadline)
                            .foregroundStyle(Theme.textSecondary)
                    } else {
                        ForEach(filteredHosts.prefix(3)) { hostRow($0) }
                    }
                } header: {
                    sectionDrillHeader("Registered hosts") {
                        List {
                            if filteredHosts.isEmpty {
                                Text("No hosts registered")
                                    .font(.subheadline)
                                    .foregroundStyle(Theme.textSecondary)
                            } else {
                                ForEach(filteredHosts) { hostRow($0) }
                            }
                        }
                        .listStyle(.insetGrouped)
                        .navigationTitle("Registered hosts")
                        .navigationBarTitleDisplayMode(.inline)
                    }
                }

                Section {
                    if filteredAuditEvents.isEmpty {
                        Text(effectiveAuditEvents.isEmpty ? "No audit events" : "No matching events")
                            .font(.subheadline)
                            .foregroundStyle(Theme.textSecondary)
                    } else {
                        ForEach(filteredAuditEvents.prefix(3)) { auditRow($0) }
                    }
                } header: {
                    sectionDrillHeader("Audit timeline") {
                        List {
                            if filteredAuditEvents.isEmpty {
                                Text("No audit events")
                                    .font(.subheadline)
                                    .foregroundStyle(Theme.textSecondary)
                            } else {
                                ForEach(filteredAuditEvents) { auditRow($0) }
                            }
                        }
                        .listStyle(.insetGrouped)
                        .navigationTitle("Audit timeline")
                        .navigationBarTitleDisplayMode(.inline)
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle("Fleet")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await model.load(); await activity.loadInvites() }
        .modifier(OptionalListSearch(query: $searchText, isPresented: $searchPresented, prompt: "Search fleet"))
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Add", systemImage: "plus") {
                    showOnboarding = true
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
        .sheet(isPresented: $showOnboarding) {
            BotOnboardingView(existingBots: model.bots) {
                Task { await model.load() }
            }
        }
        .sheet(item: $selectedBot) { bot in
            BotDetailView(bot: bot) {
                Task { await model.load() }
            }
        }
        .sheet(item: $selectedHost) { host in
            HostDetailView(
                host: host,
                linkedBot: effectiveBots.first(where: { $0.botId == host.botId }),
                onManageBot: { bot in
                    selectedHost = nil
                    selectedBot = bot
                }
            )
        }
    }

    @ViewBuilder
    private func botList(_ bots: [BotDto]) -> some View {
        if model.isLoading && bots.isEmpty {
            ProgressView().frame(maxWidth: .infinity).padding(.vertical, 24)
        } else if effectiveBots.isEmpty {
            emptyState
        } else if bots.isEmpty {
            ContentUnavailableView.search(text: searchText)
        } else {
            ForEach(bots) { bot in
                expandableBotCard(bot)
            }
        }
    }

    private func sectionDrillHeader<Destination: View>(
        _ title: String,
        @ViewBuilder destination: () -> Destination
    ) -> some View {
        NavigationLink(destination: destination) {
            HStack(spacing: 4) {
                Text(title)
                    .font(.headline.weight(.bold))
                    .foregroundStyle(Theme.textPrimary)
                    .textCase(nil)
                Image(systemName: "chevron.right")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Theme.textSecondary)
            }
            .padding(.bottom, 4)
        }
        .buttonStyle(.plain)
    }

    private func expandableBotCard(_ bot: BotDto) -> some View {
        let isExpanded = expandedBotIds.contains(bot.botId)
        let host = effectiveHosts.first(where: { $0.botId == bot.botId })
        return VStack(alignment: .leading, spacing: 6) {
            Button {
                selectedBot = bot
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
                            Text("BOT")
                                .font(.caption2.bold())
                                .foregroundStyle(Theme.botBadgeText)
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
                                if let host {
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

            Button(isExpanded ? "Hide details" : "Show details") {
                animateToggle {
                    if isExpanded {
                        expandedBotIds.remove(bot.botId)
                    } else {
                        expandedBotIds.insert(bot.botId)
                    }
                }
            }
            .font(.subheadline)
            .foregroundStyle(Theme.accent)
            .buttonStyle(.borderless)
            .padding(.leading, 58)
        }
        .padding(.vertical, 4)
        .contextMenu {
            Button {
                selectedBot = bot
            } label: {
                Label("Manage", systemImage: "slider.horizontal.3")
            }
            Button {
                animateToggle {
                    if isExpanded {
                        expandedBotIds.remove(bot.botId)
                    } else {
                        expandedBotIds.insert(bot.botId)
                    }
                }
            } label: {
                Label(isExpanded ? "Hide details" : "Show details", systemImage: isExpanded ? "chevron.up" : "chevron.down")
            }
        }
    }

    private func hostRow(_ host: FleetHostDto) -> some View {
        let isExpanded = expandedHostIds.contains(host.hostId)
        let linkedBot = effectiveBots.first(where: { $0.botId == host.botId })
        return VStack(alignment: .leading, spacing: 6) {
            Button {
                selectedHost = host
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
                            Text(host.revokedAt != nil ? "Revoked" : host.online ? "Online" : host.status.capitalized)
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

            Button(isExpanded ? "Hide details" : "Show details") {
                animateToggle {
                    if isExpanded {
                        expandedHostIds.remove(host.hostId)
                    } else {
                        expandedHostIds.insert(host.hostId)
                    }
                }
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
                    selectedBot = linkedBot
                } label: {
                    Label("Manage Bot", systemImage: "slider.horizontal.3")
                }
            }
            Button {
                animateToggle {
                    if isExpanded {
                        expandedHostIds.remove(host.hostId)
                    } else {
                        expandedHostIds.insert(host.hostId)
                    }
                }
            } label: {
                Label(isExpanded ? "Hide details" : "Show details", systemImage: isExpanded ? "chevron.up" : "chevron.down")
            }
        }
    }

    private func auditRow(_ event: FleetAuditEventDto) -> some View {
        let isExpanded = expandedAuditIds.contains(event.id)
        let headline = event.eventType.replacingOccurrences(of: ".", with: " · ").replacingOccurrences(of: "_", with: " ")
        return Button {
            animateToggle {
                if isExpanded {
                    expandedAuditIds.remove(event.id)
                } else {
                    expandedAuditIds.insert(event.id)
                }
            }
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

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let message = model.errorMessage {
                Text(message).font(.subheadline).foregroundStyle(Theme.danger)
            } else {
                Text("No agents yet")
                    .helpExplanation("Use + in the top right to create one, then connect it from the machine that will run it.")
                    .font(.subheadline.weight(.semibold)).foregroundStyle(Theme.textPrimary)
            }
        }
        .padding(.vertical, 16)
    }

    private func sectionHeader(_ title: String) -> some View {
        Text(title.uppercased())
            .font(.caption.weight(.bold)).tracking(0.7)
            .foregroundStyle(Theme.textSecondary)
            .padding(.horizontal, 4).padding(.top, 12).padding(.bottom, 2)
    }

    private var summaryStrip: some View {
        HStack(spacing: 7) {
            summaryChip(dot: Theme.online, "\(model.onlineCount) online")
            summaryChip(dot: Theme.textFaint, "\(model.offlineCount) offline")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func summaryChip(dot: Color, _ label: String) -> some View {
        HStack(spacing: 6) {
            Circle().fill(dot).frame(width: 8, height: 8)
            Text(label).font(.caption.weight(.medium)).foregroundStyle(Theme.textSecondary)
        }
        .padding(.horizontal, 11).padding(.vertical, 7)
        .background(Theme.bgRaised)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
    }

    private func botRow(_ bot: BotDto) -> some View {
        CheersEntityItem(row: CheersItemRow(
            title: bot.name,
            subtitle: statusLine(bot),
            leading: AnyView(ZStack(alignment: .bottomTrailing) {
                AvatarView(
                    seedId: bot.botId,
                    name: bot.name,
                    size: 44,
                    imageURL: app.resolveServerResourceURL(bot.avatarUrl)
                )
                Circle()
                    .fill(bot.isDisabled == true ? Theme.danger : (bot.online ? Theme.online : Theme.textFaint))
                    .frame(width: 12, height: 12)
                    .overlay(Circle().stroke(Theme.bgApp, lineWidth: 2.5))
                    .offset(x: 1, y: 1)
            }),
            criticalStatus: bot.isDisabled == true ? AnyView(Text("OFF").font(.caption2.bold()).foregroundStyle(Theme.danger)) : nil,
            status: AnyView(Text("BOT").font(.caption2.bold()).foregroundStyle(Theme.botBadgeText)),
            trailing: AnyView(Image(systemName: "chevron.right")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Theme.textFaint))
        ))
        .accessibilityHint("Opens bot management")
    }

    private func statusLine(_ bot: BotDto) -> String {
        if bot.isDisabled == true { return "Disabled" }
        if let text = bot.statusText, !text.isEmpty {
            if let emoji = bot.statusEmoji, !emoji.isEmpty { return "\(emoji) \(text)" }
            return text
        }
        return bot.online ? "Online" : "Offline"
    }
}

private struct HostDetailView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(AppModel.self) private var app
    let host: FleetHostDto
    let linkedBot: BotDto?
    let onManageBot: (BotDto) -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 14) {
                        Image(systemName: "laptopcomputer")
                            .font(.title2)
                            .foregroundStyle(host.online ? Theme.online : Theme.textSecondary)
                            .frame(width: 48, height: 48)
                            .background(Theme.bgRaised, in: Circle())
                        VStack(alignment: .leading, spacing: 3) {
                            Text(host.deviceName)
                                .font(.body.weight(.semibold))
                            Text(host.revokedAt != nil ? "Revoked" : host.online ? "Online" : host.status.capitalized)
                                .font(.subheadline)
                                .foregroundStyle(host.online ? Theme.online : Theme.textSecondary)
                        }
                    }
                    .padding(.vertical, 4)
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

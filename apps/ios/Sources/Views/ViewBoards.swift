import SwiftUI

/// ViewBoard — the channel's instrument plane, five boards behind segmented tabs.
/// Audit is REST; Plan/Cost/Sessions/Activity are WS resource reads
/// (`ChatSocket.request`). A `board_signal` frame is a data-free tick: the
/// matching board re-pulls through its own authz'd read, coalesced to one
/// refetch per 500 ms like the web client.
///
/// Everything a board shows is agent-authored and untrusted — render as inert
/// `Text` only, never markdown.
struct ViewBoardSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let channelId: String
    /// Jump the chat to a message (and optional approval request) then dismiss.
    var onJumpToMessage: ((String, String?) -> Void)? = nil

    private enum Board: String, CaseIterable {
        case plan = "Plan", cost = "Cost", sessions = "Sessions", audit = "Audit", activity = "Activity"
    }
    @State private var board: Board = .plan
    /// member id → display name shared by all boards.
    @State private var memberNames: [String: String] = [:]
    @State private var refreshTick = 0
    @State private var listenerId: UUID?
    @State private var pendingSignal: Task<Void, Never>?

    var body: some View {
        NavigationStack {
            Group {
                switch board {
                case .plan:     PlanBoardView(channelId: channelId, memberNames: memberNames, refreshTick: refreshTick)
                case .cost:     CostBoardView(channelId: channelId, memberNames: memberNames, refreshTick: refreshTick)
                case .sessions: SessionsBoardView(channelId: channelId, memberNames: memberNames)
                case .audit:    AuditBoardView(channelId: channelId, memberNames: memberNames, onJumpToMessage: onJumpToMessage)
                case .activity: ActivityBoardView(channelId: channelId, memberNames: memberNames, refreshTick: refreshTick)
                }
            }
            .navigationTitle(board.rawValue)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        Picker("Board", selection: $board) {
                            ForEach(Board.allCases, id: \.self) { value in
                                Label(value.rawValue, systemImage: icon(for: value)).tag(value)
                            }
                        }
                    } label: {
                        Label("Choose board", systemImage: icon(for: board))
                    }
                }
            }
        }
        .task {
            if let api = app.api, memberNames.isEmpty {
                let members = (try? await api.listMembers(channelId: channelId)) ?? []
                memberNames = Dictionary(members.map { ($0.memberId, $0.name) },
                                         uniquingKeysWith: { first, _ in first })
            }
            listenerId = app.addSocketListener { event in
                if case .boardSignal(let cid, _) = event, cid == channelId {
                    scheduleRefresh()
                }
            }
        }
        .onDisappear {
            if let listenerId { app.removeSocketListener(listenerId) }
            pendingSignal?.cancel()
        }
    }

    private func icon(for board: Board) -> String {
        switch board {
        case .plan: CheersSymbol.Feature.plan
        case .cost: CheersSymbol.Feature.cost
        case .sessions: CheersSymbol.Feature.sessions
        case .audit: CheersSymbol.Feature.audit
        case .activity: CheersSymbol.Feature.activity
        }
    }

    /// Coalesce bursts of board_signal ticks into one refetch per 500 ms.
    private func scheduleRefresh() {
        guard pendingSignal == nil else { return }
        pendingSignal = Task {
            try? await Task.sleep(for: .milliseconds(500))
            pendingSignal = nil
            guard !Task.isCancelled else { return }
            refreshTick += 1
        }
    }
}

// MARK: - Shared board scaffolding

private struct BoardState<T> {
    var value: T?
    var errorText: String?
    var isLoading = true
}

@ViewBuilder
private func boardStatus(isLoading: Bool, errorText: String?, isEmpty: Bool, emptyIcon: String, emptyText: String) -> some View {
    if isLoading {
        ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
    } else if let errorText {
        ContentUnavailableView("Couldn’t load board", systemImage: "exclamationmark.triangle", description: Text(errorText))
    } else if isEmpty {
        ContentUnavailableView(emptyText, systemImage: emptyIcon)
    }
}

private func shortSession(_ id: String?) -> String {
    guard let id, !id.isEmpty else { return "—" }
    return String(id.prefix(8))
}

private func fmtInt(_ value: Int64?) -> String {
    guard let value else { return "—" }
    return value.formatted(.number.grouping(.automatic))
}

private func fmtUSD(_ value: Double?) -> String {
    guard let value else { return "—" }
    return value.formatted(.currency(code: "USD").precision(.fractionLength(2...4)))
}

// MARK: - Plan

private struct PlanBoardView: View {
    @Environment(AppModel.self) private var app
    let channelId: String
    let memberNames: [String: String]
    var refreshTick: Int

    @State private var state = BoardState<[PlanCard]>()

    var body: some View {
        Group {
            if let plans = state.value, !plans.isEmpty {
                List(plans) { plan in
                    planCard(plan)
                }
                .listStyle(.insetGrouped)
            } else {
                boardStatus(isLoading: state.isLoading, errorText: state.errorText,
                            isEmpty: true, emptyIcon: "checklist", emptyText: "No plan yet")
            }
        }
        .task(id: refreshTick) { await load() }
    }

    private func planCard(_ plan: PlanCard) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            CheersWorkbenchItem(row: CheersItemRow(
                title: memberNames[plan.botId] ?? "bot",
                subtitle: shortSession(plan.sessionId),
                leading: AnyView(AvatarView(seedId: plan.botId, name: memberNames[plan.botId] ?? "bot", size: 24, monochrome: true)),
                status: AnyView(Text("PLAN").font(.caption2.bold()).foregroundStyle(Theme.accent)),
                trailing: AnyView(Text("\(plan.completed)/\(plan.total)").font(.caption.weight(.medium)).foregroundStyle(.secondary))
            ))
            if plan.total > 0 {
                ProgressView(value: Double(plan.completed), total: Double(plan.total))
            }
            entrySection("In progress", plan.entries.filter { $0.status == "in_progress" }, icon: "circle.dotted", color: .orange)
            entrySection("Pending", plan.entries.filter { $0.status != "in_progress" && $0.status != "completed" }, icon: "circle", color: .secondary)
            entrySection("Completed", plan.entries.filter { $0.status == "completed" }, icon: "checkmark.circle.fill", color: .green, struck: true)
        }
    }

    @ViewBuilder
    private func entrySection(_ title: String, _ entries: [PlanEntry], icon: String, color: Color, struck: Bool = false) -> some View {
        if !entries.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text("\(title) · \(entries.count)")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
                ForEach(entries) { entry in
                    HStack(alignment: .top, spacing: 6) {
                        Image(systemName: icon)
                            .font(.caption)
                            .foregroundStyle(color)
                            .padding(.top, 2)
                        Text(entry.content)
                            .font(.subheadline)
                            .foregroundStyle(struck ? Color.secondary : Color.primary)
                            .strikethrough(struck)
                    }
                }
            }
        }
    }

    private func load() async {
        do {
            let raw = try await app.socket.request(resource: "channel.plan.read", params: ["channel_id": channelId])
            state.value = try raw.decode(as: PlanBoardResponse.self).plans
            state.errorText = nil
        } catch {
            state.errorText = (error as? ResourceError)?.errorDescription ?? error.localizedDescription
        }
        state.isLoading = false
    }
}

// MARK: - Cost

private struct CostBoardView: View {
    @Environment(AppModel.self) private var app
    let channelId: String
    let memberNames: [String: String]
    var refreshTick: Int

    @State private var state = BoardState<[UsageRow]>()

    var body: some View {
        Group {
            if let rows = state.value, !rows.isEmpty {
                List(rows) { row in
                    usageRow(row)
                }
                .listStyle(.insetGrouped)
            } else {
                boardStatus(isLoading: state.isLoading, errorText: state.errorText,
                            isEmpty: true, emptyIcon: "dollarsign.circle", emptyText: "No usage reported yet")
            }
        }
        .task(id: refreshTick) { await load() }
    }

    private func usageRow(_ row: UsageRow) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                AvatarView(seedId: row.botId, name: memberNames[row.botId] ?? "bot", size: 24, monochrome: true)
                Text(memberNames[row.botId] ?? "bot")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
                Text(shortSession(row.sessionId))
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                Spacer()
                Text(fmtUSD(row.costUsd))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
            }
            HStack(spacing: 14) {
                metric("In", fmtInt(row.inputTokens))
                metric("Out", fmtInt(row.outputTokens))
                metric("Total", fmtInt(row.totalTokens))
                metric("Context", fmtInt(row.contextWindow))
            }
        }
    }

    private func metric(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(label).font(.caption2).foregroundStyle(.secondary)
            Text(value).font(.caption.monospaced()).foregroundStyle(.secondary)
        }
    }

    private func load() async {
        do {
            let raw = try await app.socket.request(resource: "channel.usage.read", params: ["channel_id": channelId])
            state.value = try raw.decode(as: UsageBoardResponse.self).bots
            state.errorText = nil
        } catch {
            state.errorText = (error as? ResourceError)?.errorDescription ?? error.localizedDescription
        }
        state.isLoading = false
    }
}

// MARK: - Sessions

private struct SessionsBoardView: View {
    @Environment(AppModel.self) private var app
    let channelId: String
    let memberNames: [String: String]

    @State private var state = BoardState<[SessionBoardRow]>()

    var body: some View {
        Group {
            if let sessions = state.value, !sessions.isEmpty {
                List {
                    Section("\(sessions.count) sessions") {
                        ForEach(sessions) { sessionRow($0) }
                    }
                }
                .listStyle(.insetGrouped)
            } else {
                boardStatus(isLoading: state.isLoading, errorText: state.errorText,
                            isEmpty: true, emptyIcon: "terminal", emptyText: "No active sessions")
            }
        }
        .task { await load() }
    }

    private func sessionRow(_ session: SessionBoardRow) -> some View {
        CheersWorkbenchItem(row: CheersItemRow(
            title: session.botName ?? memberNames[session.botId] ?? "bot",
            subtitle: session.workspace?.cwd,
            metadata: shortSession(session.sessionId),
            explicitLevel: .max,
            leading: AnyView(Circle().fill(session.status == "active" ? Theme.online : Theme.textSecondary).frame(width: 8, height: 8)),
            criticalStatus: session.isPrimary ? AnyView(Text("PRIMARY").font(.caption2.bold()).foregroundStyle(Theme.accent)) : nil,
            status: AnyView(Text(session.status.uppercased()).font(.caption2.bold()).foregroundStyle(session.status == "active" ? Theme.online : Theme.textMuted))
        ))
    }

    private func load() async {
        do {
            let raw = try await app.socket.request(resource: "channel.sessions.read", params: ["channel_id": channelId])
            state.value = try raw.decode(as: SessionsBoardResponse.self).sessions
            state.errorText = nil
        } catch {
            state.errorText = (error as? ResourceError)?.errorDescription ?? error.localizedDescription
        }
        state.isLoading = false
    }
}

// MARK: - Activity Stacks

private struct ActivityBoardView: View {
    @Environment(AppModel.self) private var app
    let channelId: String
    let memberNames: [String: String]
    let refreshTick: Int

    private enum ViewMode: String, CaseIterable {
        case list = "List"
        case topology = "Topology"
    }

    @State private var state = BoardState<ChannelStacksSnapshotDto>()
    @State private var legacyEvents: [ActivityBoardEvent]?
    @State private var viewMode: ViewMode = .list
    @State private var typeFilter: String = "all"
    @State private var statusFilter: String = "all"
    @State private var searchText: String = ""
    @State private var showCreateSheet = false
    @State private var selectedStack: ActivityStackDto?

    private static let statuses = ["active", "blocked", "done", "archived"]

    var body: some View {
        Group {
            if let legacyEvents {
                if legacyEvents.isEmpty {
                    boardStatus(
                        isLoading: false,
                        errorText: nil,
                        isEmpty: true,
                        emptyIcon: "waveform.path.ecg",
                        emptyText: "No activity yet"
                    )
                } else {
                    List(legacyEvents) { event in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(legacyHeadline(event))
                                .font(.subheadline)
                            if let ts = event.createdAt {
                                Text(TimeFormat.listStamp(TimeFormat.parse(ts)))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                    .listStyle(.insetGrouped)
                }
            } else if let snapshot = state.value {
                let filtered = filteredStacks(snapshot)
                VStack(spacing: 0) {
                    Picker("View", selection: $viewMode) {
                        ForEach(ViewMode.allCases, id: \.self) { mode in
                            Text(mode.rawValue).tag(mode)
                        }
                    }
                    .pickerStyle(.segmented)
                    .padding(.horizontal)
                    .padding(.vertical, 8)

                    if viewMode == .topology {
                        ActivityStackTopologyView(
                            stacks: filtered,
                            snapshot: snapshot,
                            onSelectStack: { selectedStack = $0 }
                        )
                    } else {
                        List {
                            Section {
                                Picker("Type", selection: $typeFilter) {
                                    Text("All types").tag("all")
                                    ForEach(snapshot.types) { t in
                                        Text(t.label).tag(t.key)
                                    }
                                }
                                Picker("Status", selection: $statusFilter) {
                                    Text("All statuses").tag("all")
                                    ForEach(Self.statuses, id: \.self) { s in
                                        Text(s.capitalized).tag(s)
                                    }
                                }
                            }

                            if filtered.isEmpty {
                                ContentUnavailableView(
                                    snapshot.stacks.isEmpty ? "No activity stacks" : "No matching stacks",
                                    systemImage: "square.stack.3d.up",
                                    description: Text("Create a typed stack to organize requirements, workstreams, or incidents.")
                                )
                            } else {
                                Section("Stacks (\(filtered.count))") {
                                    ForEach(filtered) { stack in
                                        let itemCount = snapshot.items.filter { $0.stackId == stack.id }.count
                                        let typeLabel = snapshot.types.first(where: { $0.key == stack.typeKey })?.label ?? stack.typeKey.capitalized
                                        Button {
                                            selectedStack = stack
                                        } label: {
                                            CheersWorkbenchItem(row: CheersItemRow(
                                                title: stack.title,
                                                subtitle: "\(typeLabel) · \(stack.status) · \(itemCount) items",
                                                explicitLevel: .medium,
                                                leading: AnyView(statusBadge(stack.status)),
                                                trailing: AnyView(
                                                    HStack(spacing: 6) {
                                                        Text(TimeFormat.listStamp(TimeFormat.parse(stack.updatedAt)))
                                                            .font(.caption)
                                                            .foregroundStyle(.secondary)
                                                        Image(systemName: "chevron.right")
                                                            .font(.caption2)
                                                            .foregroundStyle(.tertiary)
                                                    }
                                                )
                                            ))
                                        }
                                        .buttonStyle(.plain)
                                    }
                                }
                            }
                        }
                        .listStyle(.insetGrouped)
                        .searchable(text: $searchText, prompt: "Search stacks")
                    }
                }
            } else {
                boardStatus(
                    isLoading: state.isLoading,
                    errorText: state.errorText,
                    isEmpty: true,
                    emptyIcon: "square.stack.3d.up",
                    emptyText: "No activity stacks"
                )
            }
        }
        .toolbar {
            ToolbarItem(placement: .secondaryAction) {
                Button {
                    showCreateSheet = true
                } label: {
                    Label("New stack", systemImage: "plus")
                }
            }
        }
        .sheet(isPresented: $showCreateSheet) {
            CreateActivityStackSheet(
                channelId: channelId,
                types: state.value?.types ?? []
            ) { _ in
                Task { await load() }
            }
        }
        .sheet(item: $selectedStack) { stack in
            if let snapshot = state.value {
                ActivityStackDetailSheet(
                    channelId: channelId,
                    initialStack: stack,
                    snapshot: snapshot,
                    memberNames: memberNames
                ) {
                    Task { await load() }
                }
            }
        }
        .task { await load() }
        .onChange(of: refreshTick) { _, _ in
            Task { await load() }
        }
    }

    private func filteredStacks(_ snapshot: ChannelStacksSnapshotDto) -> [ActivityStackDto] {
        let q = searchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return snapshot.stacks.filter { s in
            if typeFilter != "all" && s.typeKey != typeFilter { return false }
            if statusFilter != "all" && s.status != statusFilter { return false }
            if !q.isEmpty {
                let hay = "\(s.title) \(s.typeKey) \(s.status)".lowercased()
                if !hay.contains(q) { return false }
            }
            return true
        }
    }

    private func statusBadge(_ status: String) -> some View {
        let color: Color = switch status {
        case "active": .indigo
        case "blocked": .red
        case "done": .green
        default: .secondary
        }
        return Circle()
            .fill(color)
            .frame(width: 10, height: 10)
    }

    private func legacyHeadline(_ event: ActivityBoardEvent) -> String {
        if event.eventType == "message" {
            let content = event.data?["content"]?.stringValue ?? ""
            return content.isEmpty ? "(empty message)" : content
        }
        let op = event.data?["op_type"]?.stringValue ?? "operation"
        return op.replacingOccurrences(of: "_", with: " ").capitalized
    }

    private func load() async {
        guard let api = app.api else {
            state.errorText = "Not signed in"
            state.isLoading = false
            return
        }
        do {
            state.value = try await api.listActivityStacks(channelId: channelId)
            legacyEvents = nil
            state.errorText = nil
        } catch APIError.http(let status, _) where status == 404 {
            // Connected server hasn't deployed Activity Stacks yet; fall back to channel.activity.read.
            do {
                let raw = try await app.socket.request(
                    resource: "channel.activity.read",
                    params: ["channel_id": channelId, "limit": 200, "desc": true]
                )
                legacyEvents = try raw.decode(as: ActivityBoardResponse.self).events
                state.errorText = nil
            } catch {
                state.errorText = (error as? ResourceError)?.errorDescription ?? error.localizedDescription
            }
        } catch {
            state.errorText = error.localizedDescription
        }
        state.isLoading = false
    }
}

private struct CreateActivityStackSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let channelId: String
    let types: [ActivityStackTypeDto]
    let onCreated: (ActivityStackDto) -> Void

    @State private var title = ""
    @State private var typeKey = "development"
    @State private var status = "active"
    @State private var isSaving = false
    @State private var errorText: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Title", text: $title)
                    Picker("Type", selection: $typeKey) {
                        if types.isEmpty {
                            Text("Development").tag("development")
                            Text("Requirement").tag("requirement")
                            Text("Discussion").tag("discussion")
                            Text("Review").tag("review")
                            Text("Incident").tag("incident")
                        } else {
                            ForEach(types) { t in
                                Text(t.label).tag(t.key)
                            }
                        }
                    }
                    Picker("Status", selection: $status) {
                        Text("Active").tag("active")
                        Text("Blocked").tag("blocked")
                        Text("Done").tag("done")
                        Text("Archived").tag("archived")
                    }
                } header: {
                    Text("Stack")
                } footer: {
                    if title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text("Enter a title to create this activity stack.")
                    }
                }
                if let errorText {
                    Section {
                        CheersBanner(severity: .error, message: errorText)
                    }
                }
            }
            .navigationTitle("New Activity Stack")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    CheersContentActionButton(action: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    CheersButton(
                        title: "Create",
                        variant: .plain,
                        isLoading: isSaving,
                        isDisabled: title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    ) { Task { await create() } }
                }
            }
            .onAppear {
                if let first = types.first?.key {
                    typeKey = first
                }
            }
        }
    }

    private func create() async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            let created = try await api.createActivityStack(
                channelId: channelId,
                typeKey: typeKey,
                title: title.trimmingCharacters(in: .whitespacesAndNewlines),
                status: status
            )
            onCreated(created)
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }
}

private struct ActivityStackDetailSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let channelId: String
    let initialStack: ActivityStackDto
    let snapshot: ChannelStacksSnapshotDto
    let memberNames: [String: String]
    let onChanged: () -> Void

    @State private var title: String
    @State private var status: String
    @State private var typeKey: String
    @State private var metaKey = ""
    @State private var metaVal = ""
    @State private var nodeKind = "note"
    @State private var targetId = ""
    @State private var titleOverride = ""
    @State private var linkSourceItemId = ""
    @State private var linkTargetItemId = ""
    @State private var linkRelation = "references"
    @State private var isSaving = false
    @State private var showDeleteConfirm = false
    @State private var errorText: String?

    init(
        channelId: String,
        initialStack: ActivityStackDto,
        snapshot: ChannelStacksSnapshotDto,
        memberNames: [String: String],
        onChanged: @escaping () -> Void
    ) {
        self.channelId = channelId
        self.initialStack = initialStack
        self.snapshot = snapshot
        self.memberNames = memberNames
        self.onChanged = onChanged
        _title = State(initialValue: initialStack.title)
        _status = State(initialValue: initialStack.status)
        _typeKey = State(initialValue: initialStack.typeKey)
    }

    private var stackItems: [ActivityStackItemDto] {
        snapshot.items.filter { $0.stackId == initialStack.id }
    }

    private var stackLinks: [ActivityStackLinkDto] {
        let ids = Set(stackItems.map(\.id))
        return snapshot.links.filter { ids.contains($0.sourceItemId) || ids.contains($0.targetItemId) }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Details (rev \(initialStack.revision))") {
                    TextField("Title", text: $title)
                    Picker("Type", selection: $typeKey) {
                        ForEach(snapshot.types) { t in
                            Text(t.label).tag(t.key)
                        }
                    }
                    Picker("Status", selection: $status) {
                        Text("Active").tag("active")
                        Text("Blocked").tag("blocked")
                        Text("Done").tag("done")
                        Text("Archived").tag("archived")
                    }
                    CheersButton(
                        title: "Save changes",
                        variant: .plain,
                        isLoading: isSaving,
                        isDisabled: title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    ) { Task { await saveStack() } }
                }

                Section("Metadata") {
                    ForEach(initialStack.meta.keys.sorted(), id: \.self) { key in
                        HStack {
                            Text(key).font(.caption).foregroundStyle(.secondary)
                            Spacer()
                            Text(formatMeta(initialStack.meta[key] ?? .null))
                                .font(.caption)
                                .multilineTextAlignment(.trailing)
                        }
                    }
                    HStack {
                        TextField("Key", text: $metaKey)
                            .textInputAutocapitalization(.never)
                        TextField("Value", text: $metaVal)
                        Button("Set") { Task { await patchMeta() } }
                            .disabled(isSaving || metaKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }

                Section("Items (\(stackItems.count))") {
                    if stackItems.isEmpty {
                        Text("No items attached").font(.caption).foregroundStyle(.secondary)
                    } else {
                        ForEach(stackItems) { item in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(item.titleOverride ?? item.targetId).font(.subheadline)
                                Text("\(item.nodeKind) · \(item.attributionSource)")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                            .swipeActions {
                                Button(role: .destructive) {
                                    Task { await detach(item) }
                                } label: {
                                    Label("Detach", systemImage: "trash")
                                }
                            }
                        }
                    }
                    Picker("Kind", selection: $nodeKind) {
                        ForEach(["note", "message", "trace", "artifact", "discussion", "session"], id: \.self) { kind in
                            Text(kind.capitalized).tag(kind)
                        }
                    }
                    TextField("Target ID", text: $targetId)
                        .textInputAutocapitalization(.never)
                    TextField("Title override (optional)", text: $titleOverride)
                    Button("Attach item") { Task { await attach() } }
                        .disabled(isSaving || targetId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }

                if !stackItems.isEmpty && snapshot.items.count >= 2 {
                    Section("Links (\(stackLinks.count))") {
                        ForEach(stackLinks) { link in
                            HStack {
                                Text(link.relation).font(.caption).bold()
                                Spacer()
                                Text("\(itemLabel(link.sourceItemId)) → \(itemLabel(link.targetItemId))")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .swipeActions {
                                Button(role: .destructive) {
                                    Task { await unlink(link) }
                                } label: {
                                    Label("Unlink", systemImage: "trash")
                                }
                            }
                        }
                        Picker("Source", selection: $linkSourceItemId) {
                            Text("Select item").tag("")
                            ForEach(stackItems) { item in
                                Text(item.titleOverride ?? item.targetId).tag(item.id)
                            }
                        }
                        Picker("Target", selection: $linkTargetItemId) {
                            Text("Select item").tag("")
                            ForEach(snapshot.items.filter { $0.id != linkSourceItemId }) { item in
                                Text(item.titleOverride ?? item.targetId).tag(item.id)
                            }
                        }
                        TextField("Relation", text: $linkRelation)
                            .textInputAutocapitalization(.never)
                        CheersButton(
                            title: "Link nodes",
                            variant: .plain,
                            isLoading: isSaving,
                            isDisabled: linkSourceItemId.isEmpty || linkTargetItemId.isEmpty
                        ) { Task { await linkNodes() } }
                    }
                }

                if let errorText {
                    Section {
                        CheersBanner(severity: .error, message: errorText)
                    }
                }

                Section {
                    CheersButton(
                        title: "Delete stack",
                        variant: .destructive,
                        isDisabled: isSaving
                    ) {
                        showDeleteConfirm = true
                    }
                    .confirmationDialog(
                        "Delete \(initialStack.title)?",
                        isPresented: $showDeleteConfirm,
                        titleVisibility: .visible
                    ) {
                        CheersConfirmationButton(title: "Delete stack", role: .destructive) {
                            Task { await deleteStack() }
                        }
                        CheersConfirmationButton(title: "Cancel", role: .cancel) {}
                    } message: {
                        Text("This permanently deletes the stack and its attached items and links.")
                    }
                }
            }
            .navigationTitle(initialStack.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    CheersContentActionButton(action: .dismiss) { dismiss() }
                }
            }
        }
    }

    private func itemLabel(_ id: String) -> String {
        guard let item = snapshot.items.first(where: { $0.id == id }) else { return id }
        return item.titleOverride ?? item.targetId
    }

    private func formatMeta(_ v: JSONValue) -> String {
        switch v {
        case .string(let s): return s
        case .number(let n): return String(n)
        case .bool(let b): return b ? "true" : "false"
        case .null: return "null"
        case .array(let a): return a.map { formatMeta($0) }.joined(separator: ", ")
        case .object(let o): return "\(o.count) keys"
        }
    }

    private func saveStack() async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            _ = try await api.updateActivityStack(
                channelId: channelId,
                stackId: initialStack.id,
                title: title.trimmingCharacters(in: .whitespacesAndNewlines),
                status: status,
                typeKey: typeKey,
                expectedRevision: initialStack.revision
            )
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }

    private func patchMeta() async {
        guard let api = app.api else { return }
        let key = metaKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else { return }
        let raw = metaVal.trimmingCharacters(in: .whitespacesAndNewlines)
        let val: JSONValue = raw.isEmpty ? .null : .string(raw)
        isSaving = true
        errorText = nil
        do {
            _ = try await api.updateActivityStack(
                channelId: channelId,
                stackId: initialStack.id,
                metaPatch: [key: val],
                expectedRevision: initialStack.revision
            )
            metaKey = ""
            metaVal = ""
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }

    private func attach() async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            let trimmedOverride = titleOverride.trimmingCharacters(in: .whitespacesAndNewlines)
            _ = try await api.attachActivityStackItem(
                channelId: channelId,
                stackId: initialStack.id,
                nodeKind: nodeKind,
                targetId: targetId.trimmingCharacters(in: .whitespacesAndNewlines),
                titleOverride: trimmedOverride.isEmpty ? nil : trimmedOverride
            )
            targetId = ""
            titleOverride = ""
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }

    private func detach(_ item: ActivityStackItemDto) async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            try await api.detachActivityStackItem(channelId: channelId, stackId: initialStack.id, itemId: item.id)
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }

    private func linkNodes() async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            let rel = linkRelation.trimmingCharacters(in: .whitespacesAndNewlines)
            _ = try await api.linkActivityStackNodes(
                channelId: channelId,
                sourceItemId: linkSourceItemId,
                targetItemId: linkTargetItemId,
                relation: rel.isEmpty ? "references" : rel
            )
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }

    private func unlink(_ link: ActivityStackLinkDto) async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            try await api.unlinkActivityStackNodes(channelId: channelId, linkId: link.id)
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }

    private func deleteStack() async {
        guard let api = app.api else { return }
        isSaving = true
        errorText = nil
        do {
            try await api.deleteActivityStack(channelId: channelId, stackId: initialStack.id)
            onChanged()
            dismiss()
        } catch {
            errorText = error.localizedDescription
        }
        isSaving = false
    }
}

private struct ActivityStackTopologyView: View {
    let stacks: [ActivityStackDto]
    let snapshot: ChannelStacksSnapshotDto
    let onSelectStack: (ActivityStackDto) -> Void

    private let colWidth: CGFloat = 220
    private let colSpacing: CGFloat = 36
    private let rowHeight: CGFloat = 56
    private let rowSpacing: CGFloat = 12
    private let headerHeight: CGFloat = 58
    private let padding: CGFloat = 20

    var body: some View {
        if stacks.isEmpty {
            ContentUnavailableView(
                "No activity stacks",
                systemImage: "point.3.connected.trianglepath.dotted",
                description: Text("Create stacks and link items to inspect their topology.")
            )
        } else {
            let layout = computeLayout()
            ScrollView([.horizontal, .vertical]) {
                ZStack(alignment: .topLeading) {
                    Canvas { ctx, _ in
                        for link in snapshot.links {
                            guard let src = layout.itemCenters[link.sourceItemId],
                                  let dst = layout.itemCenters[link.targetItemId] else { continue }
                            var path = Path()
                            path.move(to: src)
                            let dx = abs(dst.x - src.x) * 0.45 + 24
                            let c1 = CGPoint(x: src.x + (dst.x >= src.x ? dx : -dx), y: src.y)
                            let c2 = CGPoint(x: dst.x + (dst.x >= src.x ? -dx : dx), y: dst.y)
                            path.addCurve(to: dst, control1: c1, control2: c2)
                            ctx.stroke(path, with: .color(.indigo.opacity(0.65)), lineWidth: 1.75)

                            let mid = CGPoint(x: (src.x + dst.x) / 2, y: (src.y + dst.y) / 2 - 8)
                            ctx.draw(
                                Text(link.relation).font(.caption2).foregroundStyle(.secondary),
                                at: mid
                            )
                        }
                    }
                    .frame(width: layout.canvasSize.width, height: layout.canvasSize.height)

                    ForEach(Array(stacks.enumerated()), id: \.element.id) { colIdx, stack in
                        let x = padding + CGFloat(colIdx) * (colWidth + colSpacing)
                        let items = snapshot.items.filter { $0.stackId == stack.id }
                        VStack(alignment: .leading, spacing: rowSpacing) {
                            Button {
                                onSelectStack(stack)
                            } label: {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(stack.title)
                                        .font(.subheadline.weight(.semibold))
                                        .lineLimit(1)
                                    Text("\(stack.typeKey) · \(stack.status)")
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                }
                                .frame(width: colWidth - 20, height: headerHeight - 14, alignment: .leading)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 7)
                                .background(Color(.secondarySystemGroupedBackground))
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 10)
                                        .stroke(Color.indigo.opacity(0.35), lineWidth: 1)
                                )
                            }
                            .buttonStyle(.plain)

                            ForEach(items) { item in
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(item.titleOverride ?? item.targetId)
                                        .font(.caption.weight(.medium))
                                        .lineLimit(1)
                                    Text(item.nodeKind)
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                }
                                .frame(width: colWidth - 20, height: rowHeight - 12, alignment: .leading)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(Color(.tertiarySystemGroupedBackground))
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 8)
                                        .stroke(Color.secondary.opacity(0.25), lineWidth: 1)
                                )
                            }
                        }
                        .offset(x: x, y: padding)
                    }
                }
                .frame(width: layout.canvasSize.width, height: layout.canvasSize.height, alignment: .topLeading)
            }
        }
    }

    private func computeLayout() -> (itemCenters: [String: CGPoint], canvasSize: CGSize) {
        var centers: [String: CGPoint] = [:]
        var maxRows = 1
        for (colIdx, stack) in stacks.enumerated() {
            let x = padding + CGFloat(colIdx) * (colWidth + colSpacing) + colWidth / 2
            let items = snapshot.items.filter { $0.stackId == stack.id }
            maxRows = max(maxRows, items.count)
            for (rowIdx, item) in items.enumerated() {
                let y = padding + headerHeight + rowSpacing + CGFloat(rowIdx) * (rowHeight + rowSpacing) + rowHeight / 2
                centers[item.id] = CGPoint(x: x, y: y)
            }
        }
        let width = max(360, padding * 2 + CGFloat(stacks.count) * colWidth + CGFloat(max(0, stacks.count - 1)) * colSpacing)
        let height = max(320, padding * 2 + headerHeight + rowSpacing + CGFloat(maxRows) * (rowHeight + rowSpacing))
        return (centers, CGSize(width: width, height: height))
    }
}

// MARK: - Audit (REST — unchanged behavior, relocated from ChatView)

private struct AuditBoardView: View {
    @Environment(AppModel.self) private var app
    let channelId: String
    let memberNames: [String: String]
    var onJumpToMessage: ((String, String?) -> Void)? = nil

    @State private var events: [AuditEvent] = []
    @State private var isLoading = true
    @State private var errorText: String?
    @State private var detailEvent: AuditEvent?

    var body: some View {
        Group {
            if isLoading {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 28)
            } else if let errorText {
                ContentUnavailableView("Couldn’t load approvals", systemImage: "exclamationmark.triangle", description: Text(errorText))
            } else if events.isEmpty {
                ContentUnavailableView("No approvals recorded", systemImage: "checkmark.seal")
            } else {
                List(events) { event in
                    auditRow(event)
                }
                .listStyle(.insetGrouped)
            }
        }
        .task { await load() }
        .sheet(item: $detailEvent) { event in
            AuditDetailSheet(event: event, memberNames: memberNames)
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
        }
    }

    /// Row surfaces exactly three things — WHAT was approved, WHO asked, and the
    /// RESULT. Everything else (option id, request id, cwd, paths, actor) lives in
    /// the details sheet: a list of "Resolved / allow_always" rows carries no
    /// information, since every row says that.
    private func auditRow(_ event: AuditEvent) -> some View {
        Button {
            if let msgId = event.msgId, let onJumpToMessage {
                onJumpToMessage(msgId, event.requestId)
            } else {
                detailEvent = event
            }
        } label: {
            CheersWorkbenchItem(row: CheersItemRow(
                title: event.subject ?? event.outcomeLabel,
                subtitle: event.botId.map { memberNames[$0] ?? "bot" },
                leading: AnyView(Rectangle().fill(auditTone(event.outcome)).frame(width: 3, height: 28)),
                criticalStatus: AnyView(Text(event.outcomeLabel.uppercased()).font(.caption2.bold()).foregroundStyle(auditTone(event.outcome))),
                trailing: event.createdAt.map { timestamp in AnyView(HStack(spacing: 5) {
                    Text(TimeFormat.listStamp(TimeFormat.parse(timestamp))).font(.caption).foregroundStyle(.secondary)
                    Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                }) }
            ))
        }
        .buttonStyle(.plain)
    }

    private func load() async {
        guard let api = app.api else { isLoading = false; return }
        do {
            events = try await api.permissionAudit(channelId: channelId, limit: 100)
            isLoading = false
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
            isLoading = false
        }
    }
}

private func auditTone(_ outcome: AuditOutcome) -> Color {
    switch outcome {
    case .approved: return Theme.online
    case .denied:   return Theme.danger
    case .pending:  return Theme.warning
    case .timedOut: return Theme.textMuted
    }
}

// MARK: - Audit detail

/// Everything the audit row deliberately leaves out. Agent-authored strings are
/// rendered as inert `Text` — never markdown — since they are untrusted input.
private struct AuditDetailSheet: View {
    let event: AuditEvent
    let memberNames: [String: String]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    LabeledContent("Result", value: event.outcomeLabel)
                        .foregroundStyle(auditTone(event.outcome))
                }
                if let subject = event.subject {
                    Section("Request") {
                        Text(subject)
                            .font(.body.monospaced())
                            .textSelection(.enabled)
                    }
                }
                Section("Details") {
                    row("Requested by", memberNames[event.botId ?? ""] ?? event.botId)
                    row("Decided by", memberNames[event.actorId ?? ""] ?? event.actorId)
                    row("Decision", event.decision)
                    row("Option", event.optionId)
                    row("Tool kind", event.toolKind)
                    row("Working dir", event.cwd)
                    row("Event", event.eventType)
                    row("Time", event.createdAt.map { TimeFormat.listStamp(TimeFormat.parse($0)) })
                    row("Request id", event.requestId)
                }
            }
            .navigationTitle("Approval detail")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    CheersContentActionButton(action: .dismiss) { dismiss() }
                }
            }
        }
    }

    @ViewBuilder
    private func row(_ label: String, _ value: String?) -> some View {
        if let value, !value.isEmpty {
            LabeledContent {
                Text(value)
                    .textSelection(.enabled)
                    .multilineTextAlignment(.trailing)
            } label: {
                Text(label)
            }
        }
    }
}

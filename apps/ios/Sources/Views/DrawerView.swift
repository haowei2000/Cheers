import SwiftUI
import UIKit

/// Chats home: workspace scope, channels and direct messages. System-level
/// destinations live in the app's TabView, not in this workspace hierarchy.
struct DrawerView: View {
    @Environment(AppModel.self) private var app
    @Environment(ShellModel.self) private var shell
    var convo: ConversationListModel
    let onOpenChannel: (ChannelDto) -> Void

    @State private var query = ""
    @State private var showSearch = false
    @State private var newAsDM = false
    @State private var showNew = false
    @State private var showNewWorkspace = false
    @State private var showWorkspaceAdmin = false
    @State private var workspaceAvatarImages: [String: UIImage] = [:]
    @State private var leaveTarget: ConversationRow?
    @State private var highlightedChannelId: String?

    var body: some View {
        VStack(spacing: 0) {
            channelList
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Theme.bgApp)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Menu {
                        workspaceMenu
                    } label: {
                        HStack(spacing: 8) {
                            ZStack(alignment: .topTrailing) {
                                workspaceGlyph
                                if hasUnreadInOtherWorkspaces {
                                    Circle()
                                        .fill(Theme.accent)
                                        .frame(width: 8, height: 8)
                                        .overlay(Circle().stroke(Theme.bgApp, lineWidth: 1.5))
                                        .offset(x: 2, y: -2)
                                }
                            }
                            Text(selectedWorkspaceTitle)
                                .font(.headline)
                                .lineLimit(1)
                            Image(systemName: CheersSymbol.Action.dropdown)
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.secondary)
                        }
                    }
                    .accessibilityLabel("Choose workspace")
                }

                ToolbarItemGroup(placement: .topBarTrailing) {
                    Menu {
                        Button("New channel", systemImage: CheersSymbol.Feature.channel) {
                            newAsDM = false
                            showNew = true
                        }
                        Button("New direct message", systemImage: CheersSymbol.Feature.directMessage) {
                            newAsDM = true
                            showNew = true
                        }
                    } label: {
                        Image(systemName: CheersSymbol.Action.add)
                    }
                    .accessibilityLabel("New conversation")

                    Button("Search", systemImage: CheersSymbol.Action.search) {
                        showSearch = true
                    }
                    .labelStyle(.iconOnly)
                }


        }
        .cheersOptionalSearch(text: $query, isPresented: $showSearch, prompt: "Search conversations")
        .toolbarBackground(Theme.bgApp, for: .navigationBar)
        .toolbarBackground(.visible, for: .navigationBar)
        .sheet(isPresented: $showWorkspaceAdmin) {
            if let workspace = shell.selectedWorkspace {
                WorkspaceAdminSheet(workspace: workspace)
            }
        }
        .sheet(isPresented: $showNew) {
            NewConversationSheet(startAsDM: newAsDM) { channel in
                let workspaceName = shell.workspaces.first(where: { $0.workspaceId == channel.workspaceId })?.name
                convo.insert(channel, workspaceName: workspaceName)
            }
                .cheersSheetDetents()
        }
        .sheet(isPresented: $showNewWorkspace) {
            NewWorkspaceSheet()
                .cheersSheetDetents()
        }
        .cheersDestructiveConfirm(
            "Leave #\(leaveTarget?.channel.name ?? "channel")?",
            item: $leaveTarget,
            actionTitle: "Leave channel",
            message: "You will stop receiving messages from this channel until someone invites you again."
        ) { row in
            Task { await leave(row) }
        }
        .onChange(of: showSearch) { _, presented in
            if !presented {
                query = ""
            }
        }
        .task(id: workspaceAvatarRevision) {
            await loadWorkspaceAvatars()
        }
        .onChange(of: shell.chatsPath) { _, path in
            if path.isEmpty, highlightedChannelId != nil {
                withAnimation(.easeOut(duration: 0.25)) {
                    highlightedChannelId = nil
                }
            }
        }
        .onEdgeSwipe(.right) {
            cycleWorkspace(delta: 1)
        }
        .onEdgeSwipe(.left) {
            cycleWorkspace(delta: -1)
        }
    }

    private func cycleWorkspace(delta: Int) {
        var orderedIds: [String?] = [nil]
        if let personal = shell.personalWorkspace {
            orderedIds.append(personal.workspaceId)
        }
        orderedIds.append(contentsOf: shell.workspaces.map(\.workspaceId))
        guard orderedIds.count > 1 else { return }
        let currentId = shell.selectedWorkspace?.workspaceId
        let currentIndex = orderedIds.firstIndex(where: { $0 == currentId }) ?? 0
        let nextIndex = (currentIndex + delta + orderedIds.count) % orderedIds.count
        withAnimation(.easeInOut(duration: 0.18)) {
            shell.selectWorkspace(orderedIds[nextIndex])
        }
    }

    // MARK: Workspace bar (compact — tap OR long-press to switch)

    /// One compact row: the current workspace glyph + name, a chevron hint, and
    /// (for team workspaces) a settings gear that opens Manage workspace. Tap/long-press
    /// the name row opens the workspace switcher.
    private var selectedWorkspaceTitle: String {
        guard let ws = shell.selectedWorkspace else { return String(localized: "All conversations") }
        if shell.personalWorkspace?.workspaceId == ws.workspaceId {
            return String(localized: "Personal")
        }
        return ws.name
    }

    private var workspaceGlyph: some View {
        Group {
            if let ws = shell.selectedWorkspace {
                if shell.personalWorkspace?.workspaceId == ws.workspaceId {
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .fill(Theme.bgRaised)
                        .overlay(Image(systemName: "house.fill").font(.subheadline.weight(.medium)).foregroundStyle(Theme.textSecondary))
                } else if let image = workspaceAvatarImages[ws.workspaceId] {
                    Image(uiImage: image)
                        .resizable()
                        .renderingMode(.original)
                        .scaledToFill()
                        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
                } else {
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .fill(Theme.bgRaised)
                        .overlay(Image(systemName: "building.2").font(.subheadline.weight(.medium)).foregroundStyle(Theme.textSecondary))
                }
            } else {
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(Theme.bgRaised)
                    .overlay(Image(systemName: "square.grid.2x2").font(.subheadline.weight(.medium)).foregroundStyle(Theme.textSecondary))
            }
        }
        .frame(width: 28, height: 28)
    }

    private var totalUnreadCount: Int {
        convo.rows.reduce(0) { $0 + $1.unreadCount }
    }

    private func unreadCount(for workspaceId: String) -> Int {
        convo.rows.reduce(0) { sum, row in
            row.channel.workspaceId == workspaceId ? sum + row.unreadCount : sum
        }
    }

    private var hasUnreadInOtherWorkspaces: Bool {
        guard let selectedId = shell.selectedWorkspace?.workspaceId else { return false }
        return convo.rows.contains { row in
            row.unreadCount > 0 && row.channel.workspaceId != selectedId
        }
    }

    @ViewBuilder
    private var workspaceMenu: some View {
        workspaceMenuButton(
            title: String(localized: "All conversations"),
            systemImage: "square.grid.2x2",
            avatarImage: nil,
            unread: totalUnreadCount,
            isSelected: shell.selectedWorkspace == nil
        ) {
            shell.selectWorkspace(nil)
        }

        if let personal = shell.personalWorkspace {
            workspaceMenuButton(
                title: String(localized: "Personal"),
                systemImage: "house.fill",
                avatarImage: nil,
                unread: unreadCount(for: personal.workspaceId),
                isSelected: shell.selectedWorkspace?.workspaceId == personal.workspaceId
            ) {
                shell.selectWorkspace(personal.workspaceId)
            }
        }

        ForEach(shell.workspaces) { ws in
            workspaceMenuButton(
                title: ws.name,
                systemImage: "building.2",
                avatarImage: workspaceAvatarImages[ws.workspaceId],
                unread: unreadCount(for: ws.workspaceId),
                isSelected: shell.selectedWorkspace?.workspaceId == ws.workspaceId
            ) {
                shell.selectWorkspace(ws.workspaceId)
            }
        }

        if shell.isLoadingWorkspaces,
           shell.personalWorkspace == nil,
           shell.workspaces.isEmpty {
            Label("Loading workspaces…", systemImage: "arrow.triangle.2.circlepath")
                .foregroundStyle(Theme.textMuted)
        }

        Divider()

        Button { showNewWorkspace = true } label: {
            Label("New workspace", systemImage: "plus")
        }
        Button { showWorkspaceAdmin = true } label: {
            Label("Workspace Config", systemImage: "gearshape")
        }
        .disabled(!canConfigureSelectedWorkspace)
    }

    private func workspaceMenuButton(
        title: String,
        systemImage: String,
        avatarImage: UIImage?,
        unread: Int,
        isSelected: Bool,
        action: @escaping () -> Void
    ) -> some View {
        let labelTitle = unread > 0 ? "\(title) (\(unread))" : title
        return Toggle(isOn: Binding(
            get: { isSelected },
            set: { _ in action() }
        )) {
            Text(labelTitle)
            if let avatarImage {
                Image(uiImage: avatarImage)
                    .resizable()
                    .renderingMode(.original)
                    .scaledToFill()
                    .frame(width: 22, height: 22)
                    .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
            } else {
                Image(systemName: systemImage)
            }
        }
    }

    // MARK: Channel + DM list

    private var scopedRows: [ConversationRow] {
        convo.rows.filter { row in
            guard shell.matchesFilter(row.channel) else { return false }
            guard !query.isEmpty else { return true }
            let q = query.lowercased()
            return row.channel.displayName.lowercased().contains(q)
                || row.previewText.lowercased().contains(q)
        }
    }

    private var workspaceAvatarRevision: String {
        shell.workspaces
            .map { "\($0.workspaceId):\($0.avatarUrl ?? "")" }
            .joined(separator: "|")
    }

    private var canConfigureSelectedWorkspace: Bool {
        guard let selected = shell.selectedWorkspace else { return false }
        return shell.personalWorkspace?.workspaceId != selected.workspaceId
    }

    private func loadWorkspaceAvatars() async {
        for workspace in shell.workspaces {
            guard workspaceAvatarImages[workspace.workspaceId] == nil,
                  let url = app.resolveServerResourceURL(workspace.avatarUrl),
                  let (data, response) = try? await URLSession.shared.data(from: url),
                  (response as? HTTPURLResponse)?.statusCode == 200,
                  let image = UIImage(data: data)
            else { continue }
            workspaceAvatarImages[workspace.workspaceId] = image
        }
    }

    private var channelList: some View {
        List {
            if scopedRows.isEmpty {
                ContentUnavailableView(
                    query.isEmpty ? "No conversations" : "No results",
                    systemImage: query.isEmpty ? "bubble.left.and.bubble.right" : "magnifyingglass",
                    description: Text(query.isEmpty ? "Create a channel or start a direct message." : "Try a different search term.")
                )
                .listRowSeparator(.hidden)
            } else {
                ForEach(scopedRows) { row in
                    drawerRow(row)
                        .listRowInsets(EdgeInsets())
                        .listRowSeparator(.visible)
                        .listRowSeparatorTint(Color(uiColor: .separator))
                        .alignmentGuide(.listRowSeparatorLeading) { _ in 80 }
                }
            }
        }
        .listStyle(.plain)
        .refreshable { await convo.load() }
    }

    private func drawerRow(_ row: ConversationRow) -> some View {
        Button {
            highlightedChannelId = row.channel.channelId
            onOpenChannel(row.channel)
        } label: {
            ConversationRowView(row: row)
                .padding(.horizontal, 16)
        }
        .buttonStyle(DrawerRowButtonStyle(isSelected: highlightedChannelId == row.channel.channelId))
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button {
                Task { await toggleMute(row) }
            } label: {
                Label(
                    convo.isMuted(channelId: row.channel.channelId) ? "Unmute" : "Mute",
                    systemImage: convo.isMuted(channelId: row.channel.channelId) ? "bell" : "bell.slash"
                )
            }
            .tint(.orange)
            if !row.channel.isDM {
                Button(role: .destructive) {
                    leaveTarget = row
                } label: {
                    Label("Leave", systemImage: "rectangle.portrait.and.arrow.right")
                }
            }
            if row.unreadCount > 0 {
                Button {
                    Task { await markRead(row) }
                } label: {
                    Label("Mark Read", systemImage: "envelope.open")
                }
                .tint(.blue)
            }
        }
        .contextMenu {
            Button {
                Task { await toggleMute(row) }
            } label: {
                Label(
                    convo.isMuted(channelId: row.channel.channelId) ? "Unmute channel" : "Mute channel",
                    systemImage: convo.isMuted(channelId: row.channel.channelId) ? "bell" : "bell.slash"
                )
            }
            if !row.channel.isDM {
                Button(role: .destructive) {
                    leaveTarget = row
                } label: {
                    Label("Leave channel", systemImage: "rectangle.portrait.and.arrow.right")
                }
            }
            if row.unreadCount > 0 {
                Button {
                    Task { await markRead(row) }
                } label: {
                    Label("Mark Read", systemImage: "envelope.open")
                }
            }
        }
    }

    private func markRead(_ row: ConversationRow) async {
        do {
            try await app.api?.markRead(channelId: row.channel.channelId)
            convo.markRead(channelId: row.channel.channelId)
        } catch {
            // Keep the badge if the server did not accept the read receipt.
        }
    }

    private func leave(_ row: ConversationRow) async {
        defer { leaveTarget = nil }
        do {
            try await app.api?.leaveChannel(channelId: row.channel.channelId)
            convo.remove(channelId: row.channel.channelId)
            shell.clearCurrentChannel(ifMatching: row.channel.channelId)
        } catch {
            // Keep the row in place; a refresh or the channel settings surface can retry.
        }
    }

    private func toggleMute(_ row: ConversationRow) async {
        let muted = !convo.isMuted(channelId: row.channel.channelId)
        do {
            try await app.api?.setChannelMuted(channelId: row.channel.channelId, muted: muted)
            convo.setMuted(channelId: row.channel.channelId, muted: muted)
        } catch {
            // The control reflects the server-synced state, so do not change it on failure.
        }
    }

}

private struct DrawerRowButtonStyle: ButtonStyle {
    let isSelected: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                (configuration.isPressed || isSelected)
                    ? Color(uiColor: .systemFill)
                    : Color.clear
            )
            .contentShape(Rectangle())
    }
}

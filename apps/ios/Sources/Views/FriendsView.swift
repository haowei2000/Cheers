import SwiftUI

/// Friends list, requests, exact username-or-ID lookup, and blocked users.
struct FriendsView: View {
    @Environment(AppModel.self) private var app
    @Environment(ShellModel.self) private var shell

    @State private var friends: [FriendDto] = []
    @State private var incoming: [FriendRequestDto] = []
    @State private var outgoing: [FriendRequestDto] = []
    @State private var blocked: [BlockedUserDto] = []
    @State private var addQuery = ""
    @State private var searchHit: UserSearchResultDto?
    @State private var showAddFriend = false
    @State private var searchText = ""
    @State private var searchPresented = false
    @State private var friendToRemove: FriendDto?
    @State private var friendToBlock: FriendDto?
    @State private var selectedRequest: (req: FriendRequestDto, incoming: Bool)?
    @State private var userToUnblock: BlockedUserDto?
    @State private var isLoading = true
    @State private var isBusy = false
    @State private var errorText: String?

    private var filteredFriends: [FriendDto] {
        guard !searchText.isEmpty else { return friends }
        return friends.filter {
            ($0.displayName ?? $0.username).localizedCaseInsensitiveContains(searchText)
                || $0.username.localizedCaseInsensitiveContains(searchText)
        }
    }

    private var filteredIncoming: [FriendRequestDto] {
        guard !searchText.isEmpty else { return incoming }
        return incoming.filter {
            ($0.displayName ?? $0.username).localizedCaseInsensitiveContains(searchText)
                || $0.username.localizedCaseInsensitiveContains(searchText)
        }
    }

    private var filteredOutgoing: [FriendRequestDto] {
        guard !searchText.isEmpty else { return outgoing }
        return outgoing.filter {
            ($0.displayName ?? $0.username).localizedCaseInsensitiveContains(searchText)
                || $0.username.localizedCaseInsensitiveContains(searchText)
        }
    }

    private var filteredBlocked: [BlockedUserDto] {
        guard !searchText.isEmpty else { return blocked }
        return blocked.filter {
            ($0.displayName ?? $0.username).localizedCaseInsensitiveContains(searchText)
                || $0.username.localizedCaseInsensitiveContains(searchText)
        }
    }

    var body: some View {
        Group {
            if isLoading {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if friends.isEmpty && incoming.isEmpty && outgoing.isEmpty && blocked.isEmpty {
                ContentUnavailableView {
                    Label("No Friends Yet", systemImage: "person.2")
                        .helpExplanation("Use the top-right add button to add someone by username or user ID.")
                }
            } else if !searchText.isEmpty && filteredFriends.isEmpty && filteredIncoming.isEmpty && filteredOutgoing.isEmpty && filteredBlocked.isEmpty {
                ContentUnavailableView.search(text: searchText)
            } else {
                List {
                    if !filteredIncoming.isEmpty {
                        Section("Incoming Requests (\(filteredIncoming.count))") {
                            ForEach(filteredIncoming) { req in
                                requestRow(req, incoming: true)
                            }
                        }
                    }
                    if !filteredOutgoing.isEmpty {
                        Section("Sent Requests") {
                            ForEach(filteredOutgoing) { req in
                                requestRow(req, incoming: false)
                            }
                        }
                    }
                    Section("Friends") {
                        if filteredFriends.isEmpty {
                            Text(friends.isEmpty ? "No friends yet" : "No matching friends")
                                .font(.subheadline)
                                .foregroundStyle(Theme.textSecondary)
                        } else {
                            ForEach(filteredFriends) { friend in
                                friendRow(friend)
                            }
                        }
                    }
                    if !filteredBlocked.isEmpty {
                        Section("Blocked") {
                            ForEach(filteredBlocked) { user in
                                blockedRow(user)
                            }
                        }
                    }
                }
                .listStyle(.insetGrouped)
                .refreshable { await reload() }
            }
        }
        .navigationTitle("Friends")
        .navigationBarTitleDisplayMode(.inline)
        .modifier(OptionalListSearch(query: $searchText, isPresented: $searchPresented, prompt: "Search friends"))
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Add Friend", systemImage: "person.badge.plus") {
                    showAddFriend = true
                }
                .labelStyle(.iconOnly)

                Button("Search", systemImage: "magnifyingglass") {
                    searchPresented = true
                }
                .labelStyle(.iconOnly)
            }
        }
        .sheet(isPresented: $showAddFriend, onDismiss: resetAddForm) {
            addFriendSheet
        }
        .alert(
            "Couldn’t update friends",
            isPresented: Binding(
                get: { errorText != nil },
                set: { if !$0 { errorText = nil } }
            )
        ) {
            CheersConfirmationButton(title: "OK", role: .cancel) { errorText = nil }
        } message: {
            Text(errorText ?? "")
        }
        .confirmationDialog(
            "Remove friend?",
            isPresented: Binding(
                get: { friendToRemove != nil },
                set: { if !$0 { friendToRemove = nil } }
            ),
            titleVisibility: .visible
        ) {
            CheersConfirmationButton(title: "Remove Friend", role: .destructive) {
                guard let friend = friendToRemove else { return }
                friendToRemove = nil
                Task { await remove(friendId: friend.friendId) }
            }
            CheersConfirmationButton(title: "Cancel", role: .cancel) { friendToRemove = nil }
        }
        .confirmationDialog(
            "Block this person?",
            isPresented: Binding(
                get: { friendToBlock != nil },
                set: { if !$0 { friendToBlock = nil } }
            ),
            titleVisibility: .visible
        ) {
            CheersConfirmationButton(title: "Block", role: .destructive) {
                guard let friend = friendToBlock else { return }
                friendToBlock = nil
                Task { await block(userId: friend.friendId) }
            }
            CheersConfirmationButton(title: "Cancel", role: .cancel) { friendToBlock = nil }
        } message: {
            Text("They won’t be able to contact you or send a friend request.")
        }
        .confirmationDialog(
            selectedRequest?.incoming == true ? "Friend request from @\(selectedRequest?.req.username ?? "")" : "Cancel sent request to @\(selectedRequest?.req.username ?? "")?",
            isPresented: Binding(
                get: { selectedRequest != nil },
                set: { if !$0 { selectedRequest = nil } }
            ),
            titleVisibility: .visible
        ) {
            if let item = selectedRequest {
                if item.incoming {
                    CheersConfirmationButton(title: "Accept") {
                        selectedRequest = nil
                        Task { await accept(userId: item.req.userId) }
                    }
                    CheersConfirmationButton(title: "Decline", role: .destructive) {
                        selectedRequest = nil
                        Task { await cancelRequest(friendshipId: item.req.friendshipId) }
                    }
                } else {
                    CheersConfirmationButton(title: "Cancel Request", role: .destructive) {
                        selectedRequest = nil
                        Task { await cancelRequest(friendshipId: item.req.friendshipId) }
                    }
                }
            }
            CheersConfirmationButton(title: "Cancel", role: .cancel) { selectedRequest = nil }
        }
        .confirmationDialog(
            "Unblock @\(userToUnblock?.username ?? "")?",
            isPresented: Binding(
                get: { userToUnblock != nil },
                set: { if !$0 { userToUnblock = nil } }
            ),
            titleVisibility: .visible
        ) {
            CheersConfirmationButton(title: "Unblock") {
                guard let user = userToUnblock else { return }
                userToUnblock = nil
                Task { await unblock(userId: user.userId) }
            }
            CheersConfirmationButton(title: "Cancel", role: .cancel) { userToUnblock = nil }
        }
        .task { await reload() }
    }

    @ViewBuilder
    private func friendRow(_ friend: FriendDto) -> some View {
        Button {
            Task { await openDM(userId: friend.friendId) }
        } label: {
            CheersEntityItem(row: CheersItemRow(
                title: friend.displayName ?? friend.username,
                subtitle: "@\(friend.username)",
                leading: avatar(id: friend.friendId, name: friend.displayName ?? friend.username, rawURL: friend.avatarURL),
                trailing: AnyView(Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(Theme.textFaint))
            ))
        }
        .buttonStyle(.plain)
        .disabled(isBusy)
        .swipeActions {
            Button(role: .destructive) {
                friendToRemove = friend
            } label: {
                Label("Remove", systemImage: "person.badge.minus")
            }
            Button(role: .destructive) {
                friendToBlock = friend
            } label: {
                Label("Block", systemImage: "hand.raised")
            }
        }
        .contextMenu {
            Button {
                Task { await openDM(userId: friend.friendId) }
            } label: {
                Label("Open Direct Message", systemImage: "bubble.left")
            }
            Button(role: .destructive) {
                friendToRemove = friend
            } label: {
                Label("Remove Friend", systemImage: "person.badge.minus")
            }
            Button(role: .destructive) {
                friendToBlock = friend
            } label: {
                Label("Block", systemImage: "hand.raised")
            }
        }
    }

    @ViewBuilder
    private func blockedRow(_ user: BlockedUserDto) -> some View {
        Button {
            userToUnblock = user
        } label: {
            CheersEntityItem(row: CheersItemRow(
                title: user.displayName ?? user.username,
                subtitle: "@\(user.username)",
                leading: avatar(id: user.userId, name: user.displayName ?? user.username, rawURL: user.avatarURL),
                criticalStatus: AnyView(Text("BLOCKED").font(.caption2.bold()).foregroundStyle(Theme.danger)),
                trailing: AnyView(Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(Theme.textFaint))
            ))
        }
        .buttonStyle(.plain)
        .disabled(isBusy)
        .swipeActions {
            Button {
                Task { await unblock(userId: user.userId) }
            } label: {
                Label("Unblock", systemImage: "hand.raised.slash")
            }
        }
    }

    @ViewBuilder
    private func requestRow(_ req: FriendRequestDto, incoming: Bool) -> some View {
        Button {
            selectedRequest = (req, incoming)
        } label: {
            CheersEntityItem(row: CheersItemRow(
                title: req.displayName ?? req.username,
                subtitle: "@\(req.username)",
                leading: avatar(id: req.userId, name: req.displayName ?? req.username, rawURL: req.avatarURL),
                criticalStatus: AnyView(Text(incoming ? "INCOMING" : "SENT").font(.caption2.bold()).foregroundStyle(incoming ? Theme.warning : Theme.textMuted)),
                trailing: AnyView(Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(Theme.textFaint))
            ))
        }
        .buttonStyle(.plain)
        .disabled(isBusy)
        .swipeActions {
            if incoming {
                Button {
                    Task { await accept(userId: req.userId) }
                } label: {
                    Label("Accept", systemImage: "checkmark")
                }
                .tint(Theme.accent)
            }
            Button(incoming ? "Decline" : "Cancel", role: .destructive) {
                Task { await cancelRequest(friendshipId: req.friendshipId) }
            }
        }
    }

    private var addFriendForm: some View {
        Form {
            Section {
                TextField("Username or user ID", text: $addQuery)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.search)
                    .onSubmit {
                        guard !addQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
                        Task { await search() }
                    }
                CheersButton(
                    title: "Look Up",
                    systemImage: "magnifyingglass",
                    variant: .plain,
                    isLoading: isBusy,
                    isDisabled: addQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ) {
                    Task { await search() }
                }
            }
            .helpExplanation("Enter an exact username or user ID.")

            if let hit = searchHit {
                Section("Result") {
                    CheersEntityItem(row: CheersItemRow(
                        title: hit.displayName ?? hit.username,
                        subtitle: "@\(hit.username)",
                        leading: avatar(id: hit.userId, name: hit.displayName ?? hit.username, rawURL: hit.avatarURL)
                    ))
                    CheersButton(
                        title: "Send Friend Request",
                        systemImage: "person.badge.plus",
                        variant: .primary,
                        isDisabled: isBusy,
                        fullWidth: true
                    ) {
                        Task { await sendRequest(userId: hit.userId) }
                    }
                }
            }
        }
    }

    private var addFriendSheet: some View {
        NavigationStack {
            addFriendForm
                .navigationTitle("Add Friend")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { showAddFriend = false }
                    }
                }
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
        }
    }

    private func resetAddForm() {
        addQuery = ""
        searchHit = nil
        errorText = nil
    }

    private var blockedList: some View {
        Group {
            if blocked.isEmpty {
                ContentUnavailableView {
                    Label("No Blocked Users", systemImage: "hand.raised")
                        .helpExplanation("People you block will appear here.")
                }
            } else {
                List {
                    ForEach(blocked) { user in
                        CheersEntityItem(row: CheersItemRow(
                            title: user.displayName ?? user.username,
                            subtitle: "@\(user.username)",
                            leading: avatar(id: user.userId, name: user.displayName ?? user.username, rawURL: user.avatarURL),
                            criticalStatus: AnyView(CheersBadge(text: "BLOCKED", tone: .danger)),
                            actions: AnyView(
                                CheersButton(title: "Unblock", variant: .secondary, isDisabled: isBusy) {
                                    Task { await unblock(userId: user.userId) }
                                }
                            )
                        ))
                    }
                }
                .listStyle(.plain)
                .refreshable { await reload() }
            }
        }
    }

    private func avatar(id: String, name: String, rawURL: String?) -> AnyView {
        AnyView(AvatarView(
            seedId: id,
            name: name,
            size: Theme.avatarList,
            imageURL: app.resolveServerResourceURL(rawURL)
        ))
    }

    private func reload() async {
        guard let api = app.api else { return }
        isLoading = true
        errorText = nil
        defer { isLoading = false }
        do {
            async let f = api.listFriends()
            async let i = api.listFriendRequests(direction: "incoming")
            async let o = api.listFriendRequests(direction: "outgoing")
            async let b = api.blockedUsers()
            friends = try await f
            incoming = try await i
            outgoing = try await o
            blocked = try await b
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func search() async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        errorText = nil
        searchHit = nil
        defer { isBusy = false }
        do {
            let q = addQuery.trimmingCharacters(in: .whitespacesAndNewlines)
            let results = try await api.searchUsers(query: q)
            searchHit = results.first
            if results.isEmpty {
                errorText = String(localized: "No user found for that username or ID.")
            }
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func sendRequest(userId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            _ = try await api.sendFriendRequest(friendId: userId)
            searchHit = nil
            addQuery = ""
            await reload()
            showAddFriend = false
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func accept(userId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            _ = try await api.acceptFriendRequest(userId: userId)
            await reload()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func remove(friendId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            try await api.removeFriend(friendId: friendId)
            await reload()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func cancelRequest(friendshipId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            try await api.cancelFriendRequest(friendshipId: friendshipId)
            await reload()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func block(userId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            try await api.blockUser(userId)
            await reload()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func unblock(userId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            try await api.unblockUser(userId)
            await reload()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func openDM(userId: String) async {
        guard let api = app.api, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            let channel = try await api.createDM(userId: userId)
            shell.openChat(channel)
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }
}

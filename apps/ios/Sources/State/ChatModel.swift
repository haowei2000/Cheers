import Foundation
import Observation
import os
import CheersSubmissionCore
import CheersContracts

private let chatPerformanceSignposter = OSSignposter(
    subsystem: "app.cheers.ios",
    category: "ChatPerformance"
)

/// An entry in the composer's @-mention picker: a channel member (user/bot) or
/// a group token. Mirrors the web MessageComposer's MentionCandidate.
struct MentionCandidate: Identifiable, Hashable {
    /// Picker order: bots (primary @target) → group tokens → people.
    enum Kind: Int {
        case bot = 0, group = 1, user = 2
    }

    /// Member id, or for `.group` the token itself (sent as a mention_name).
    let id: String
    let kind: Kind
    /// Drives the inserted "@label" text.
    let label: String
    let sublabel: String?
    /// Real channel-member avatar. Group mentions intentionally have none.
    let avatarURL: String?
    /// Bots report connector liveness; users have no comparable presence value.
    let isOnline: Bool?

    init(
        id: String,
        kind: Kind,
        label: String,
        sublabel: String?,
        avatarURL: String? = nil,
        isOnline: Bool? = nil
    ) {
        self.id = id
        self.kind = kind
        self.label = label
        self.sublabel = sublabel
        self.avatarURL = avatarURL
        self.isOnline = isOnline
    }

    /// The single group token exposed by the composer. The server may retain
    /// additional routing aliases for compatibility, but presenting all of
    /// them here makes the mobile mention picker needlessly repetitive.
    static let groups: [MentionCandidate] = [
        MentionCandidate(id: "all", kind: .group, label: "all", sublabel: "Everyone in the channel"),
    ]
}

/// Per-channel chat state: paginated history, realtime updates, sending.
/// Ordering mirrors the web client (frontend ChannelView sortMessages):
/// ascending `channel_seq`, in-flight messages (seq == nil) last.
@MainActor
@Observable
final class ChatModel {
    private(set) var channel: ChannelDto

    private(set) var messages: [MessageDto] = []
    private(set) var discussions: [DiscussionSummaryDto] = []
    private(set) var selectedDiscussionRoot: MessageDto?
    private(set) var discussionReplies: [MessageDto] = []
    private(set) var discussionNextCursor: String?
    private(set) var discussionHasMoreBefore = false
    private(set) var isLoadingDiscussions = false
    private(set) var isLoadingDiscussion = false
    private(set) var isLoadingOlderDiscussionReplies = false
    var selectedDiscussionId: String?
    var isCreatingDiscussion = false
    private(set) var hasMoreBefore = false
    /// The active window has paged far enough into history that its newest
    /// rows were released. The UI offers an explicit return-to-latest action
    /// rather than silently keeping an unbounded transcript in memory.
    private(set) var hasTrimmedNewer = false
    private(set) var isLoading = false
    private(set) var isLoadingOlder = false
    private(set) var isSending = false
    private(set) var pendingSubmission: PendingSubmission?
    var errorMessage: String?
    var pendingAIConsent: [AIDataDisclosure] = []
    var composerText = ""
    /// Bot turn whose suggestions the reader closed; a new turn shows its own.
    private(set) var dismissedSuggestionMsgId: String?
    /// Also acknowledges sends retried from the consent sheet.
    private(set) var confirmedDraft: ConfirmedDraft?
    /// Ask the leaf composer to apply an external prefill and focus itself.
    private(set) var composerPrefillTick = 0
    /// Stable mention request consumed by the leaf composer against its live
    /// local draft, so an external shortcut never replaces text the model has
    /// intentionally not observed on every keystroke.
    private(set) var composerPrefillMention: MentionCandidate?
    /// Message being replied to (set by the bubble context menu); sent as
    /// reply_to_msg_id and cleared on success.
    var replyTo: MessageDto?
    /// Composer session target: nil = Auto (route by @mention to each bot's
    /// primary), else pins delivery to one bot session.
    var selectedSessionId: String?
    /// Bot members of this channel — the session/model picker's candidate bots.
    private(set) var botMembers: [ChannelMemberDto] = []
    private(set) var channelMembers: [ChannelMemberDto] = []
    /// Pending proactive claims are a channel-level queue. They are not derived
    /// from timeline cards because a confirmation message may be paged out or a
    /// push may open the channel after it was created.
    private(set) var pendingTaskClaims: [TaskClaimDto] = []
    private(set) var taskClaimBusyId: String?
    /// Channel members (users + bots) as picker entries, group tokens included —
    /// the composer's @-mention pool.
    private(set) var mentionPool: [MentionCandidate] = MentionCandidate.groups
    /// Live per-message agent activity. Kept after completion so the status
    /// control does not move or lose its count when the final token arrives.
    private(set) var liveTraceEvents: [String: [TraceEventDto]] = [:]
    /// Small observation token used by the UIKit-backed timeline to reconfigure
    /// only the owning message row when a trace frame arrives.
    private(set) var traceRevision = 0
    /// Mentions the user has picked in the current draft. Routing source of
    /// truth: only entries whose "@label" token survives in the text are sent.
    var pickedMentions: [MentionCandidate] = []
    var pendingFiles: [MessageFileRef] = []
    var pendingContext: [ResourceContextItem] = []

    /// Bumped when the view should FOLLOW to the bottom — only honoured while the
    /// reader is already parked at the bottom. Incoming messages and streaming
    /// deltas use this: yanking a reader who scrolled up is the "can't scroll" bug.
    private(set) var followBottomTick = 0

    /// Bumped when the view must scroll to the bottom regardless of position —
    /// the reader's own action (sending, opening the channel) asked for it.
    private(set) var forceBottomTick = 0

    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private var listenerId: UUID?
    @ObservationIgnored private var highestSeq: Int64 = 0
    @ObservationIgnored private var loadedOnce = false
    /// memberId → display name, used to resolve senders on live WS frames
    /// (the gateway's `message`/`message_done` frames omit `sender_name`).
    @ObservationIgnored private var memberNames: [String: String] = [:]
    @ObservationIgnored private var taskClaimPoll: Task<Void, Never>?
    @ObservationIgnored private var claimRevalidationTask: Task<Void, Never>?
    @ObservationIgnored private var memberRefreshTask: Task<Void, Never>?
    @ObservationIgnored private var discussionRefreshTask: Task<Void, Never>?
    @ObservationIgnored private var discussionQuery = ""

    init(channel: ChannelDto) {
        self.channel = channel
    }

    /// Cached-model reuse (ChatModelStore): keep the channel DTO fresh
    /// (rename / purpose edits) without dropping the loaded history.
    func refresh(channel: ChannelDto) {
        self.channel = channel
    }

    // MARK: Lifecycle

    func attach(_ app: AppModel) {
        self.app = app
        if listenerId == nil {
            listenerId = app.addSocketListener { [weak self] event in
                self?.handle(event)
            }
        }
        app.socket.subscribe(channelId: channel.channelId)
        startTaskClaimPolling()
        scheduleClaimRevalidation()
        Task { await recoverPendingSubmission() }
    }

    /// Keep a cached model's re-entry render bounded: a long scrollback session
    /// piles up many pages, and re-rendering hundreds of rows would trade the
    /// network stall for a layout stall. Older pages stay reachable through
    /// loadOlder — hasMoreBefore flips back on when we trim.
    private static let detachKeepCount = 100
    /// Long chat transcripts must remain bounded while a channel stays open,
    /// not only after navigation away. Two hundred keeps roughly four pages
    /// available around the reader while avoiding an ever-growing LazyVStack.
    private static let activeWindowLimit = 200

    func detach() {
        if let listenerId, let app {
            app.removeSocketListener(listenerId)
        }
        listenerId = nil
        taskClaimPoll?.cancel()
        taskClaimPoll = nil
        claimRevalidationTask?.cancel()
        claimRevalidationTask = nil
        memberRefreshTask?.cancel()
        memberRefreshTask = nil
        discussionRefreshTask?.cancel()
        discussionRefreshTask = nil
        if messages.count > Self.detachKeepCount {
            messages = Array(messages.suffix(Self.detachKeepCount))
            hasMoreBefore = true
        }
        // Flush the latest immutable DTO snapshot. The cache's ModelActor does
        // the expensive work away from the UI executor.
        persistNow()
    }

    // MARK: Persistence (offline-first cache)

    /// Coalesce bursts (including streaming tokens) into one cache snapshot.
    /// The task waits on the main actor, but the actual encode/database work is
    /// isolated inside MessageStore's ModelActor.
    @ObservationIgnored private var needsPersistence = false
    @ObservationIgnored private var persistenceTask: Task<Void, Never>?
    @ObservationIgnored private var persistenceGeneration = UUID()

    private func schedulePersist() {
        guard loadedOnce else { return }
        needsPersistence = true
        persistenceTask?.cancel()
        let generation = UUID()
        persistenceGeneration = generation
        let store = app?.messageStore
        let channelId = channel.channelId
        let snapshot = messages
        let more = hasMoreBefore
        persistenceTask = Task {
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled, let store else { return }
            await store.save(channelId: channelId, messages: snapshot, hasMoreBefore: more)
            guard !Task.isCancelled, persistenceGeneration == generation else { return }
            needsPersistence = false
        }
    }

    private func persistNow() {
        guard loadedOnce, needsPersistence, let store = app?.messageStore else { return }
        persistenceTask?.cancel()
        persistenceGeneration = UUID()
        let channelId = channel.channelId
        let snapshot = messages
        let more = hasMoreBefore
        persistenceTask = Task {
            await store.save(channelId: channelId, messages: snapshot, hasMoreBefore: more)
        }
        needsPersistence = false
    }

    // MARK: History

    func loadInitial() async {
        guard let api = app?.api else { return }
        defer { scheduleClaimRevalidation() }
        if channel.isDiscuss {
            async let membersTask: Void = refreshMembers()
            await loadDiscussions()
            await membersTask
            loadedOnce = true
            markRead()
            return
        }
        if loadedOnce {
            if hasTrimmedNewer {
                await loadLatest()
                return
            }
            // Warm re-entry on a cached model: the in-memory history renders
            // immediately; just park at the bottom, stamp read, and heal
            // whatever landed while we were detached via the same since_seq
            // contract the subscribe ack uses. Members refresh in the
            // background (someone may have joined while we were away).
            forceBottomTick += 1
            markRead()
            Task { await self.refreshMembers() }
            await catchUp()
            return
        }
        isLoading = true
        defer { isLoading = false }

        // Offline-first: a cold start (fresh model, e.g. after app relaunch)
        // renders the persisted window immediately; the network refresh below
        // then lands on top. If it fails, the cached history stays readable.
        if messages.isEmpty, let cached = await app?.messageStore.load(channelId: channel.channelId) {
            messages = sorted(cached.messages.map { withResolvedSender(preservingClaimProjection($0)) })
            hasMoreBefore = cached.hasMoreBefore
            highestSeq = messages.compactMap(\.channelSeq).max() ?? 0
            forceBottomTick += 1
        }

        do {
            // Members are fetched alongside history so live bot frames (which
            // carry no sender_name) can show the real name, not "Bot". A
            // members failure is non-fatal.
            async let membersTask: Void = refreshMembers()
            let response = try await api.listMessages(channelId: channel.channelId, limit: 50)
            await membersTask
            let fresh = response.messages.map { withResolvedSender(preservingClaimProjection($0)) }
            let freshOldestSeq = fresh.compactMap(\.channelSeq).min() ?? 0
            if messages.isEmpty {
                messages = sorted(fresh)
                hasMoreBefore = response.meta?.hasMoreBefore ?? false
            } else if (response.meta?.hasMoreBefore ?? false), freshOldestSeq > highestSeq + 1 {
                // More landed while we were offline than one page covers: the
                // disk window and the fresh page aren't contiguous. Keep only
                // the fresh page so upward pagination stays gap-free (the
                // dropped rows are still on the server, reachable via loadOlder).
                messages = sorted(fresh)
                hasMoreBefore = true
            } else {
                for message in fresh {
                    upsert(message)
                }
                // hasMoreBefore keeps the disk value: our locally cached rows
                // extend below the fresh page, and whether history exists
                // beyond THEM is what the stored flag answers.
            }
            highestSeq = messages.compactMap(\.channelSeq).max() ?? 0
            hasTrimmedNewer = false
            loadedOnce = true
            forceBottomTick += 1
            markRead()
            schedulePersist()
        } catch {
            report(error)
        }
    }

    func grantPendingAIConsentAndRetry() async {
        guard let api = app?.api, !pendingAIConsent.isEmpty else { return }
        do {
            for disclosure in pendingAIConsent {
                guard matchesSubmissionIdentity(api) else { return }
                try await api.grantAIConsent(channelId: channel.channelId, disclosure: disclosure)
            }
            guard matchesSubmissionIdentity(api) else { return }
            pendingAIConsent = []
            if pendingSubmission != nil { await recoverPendingSubmission(reviewed: true) }
            else { _ = await send() }
        } catch APIError.http(let status, _) where status == 409 {
            guard matchesSubmissionIdentity(api) else { return }
            // The grant raced a policy change. Recover the exact saved send
            // to obtain its current refusal, then require a fresh review.
            // Never keep approving the stale disclosure or grant unseen terms.
            pendingAIConsent = []
            await recoverPendingSubmission(reviewed: true)
        } catch {
            guard matchesSubmissionIdentity(api) else { return }
            report(error)
        }
    }

    /// Refreshes the member-name map, bot roster and @-mention pool; a failure
    /// is non-fatal. Also runs on warm re-entry, so a member who joined while
    /// we were away shows up in the picker without a cold reload.
    func refreshMembers() async {
        guard let api = app?.api else { return }
        guard let members = try? await api.listMembers(channelId: channel.channelId) else { return }
        memberNames = Dictionary(
            members.map { ($0.memberId, $0.name) },
            uniquingKeysWith: { first, _ in first }
        )
        botMembers = members.filter { $0.memberType == "bot" }
        channelMembers = members
        mentionPool = MentionCandidate.groups + members
            .filter { $0.memberType == "user" || $0.memberType == "bot" }
            .map { member in
                MentionCandidate(
                    id: member.memberId,
                    kind: member.isBot ? .bot : .user,
                    label: member.name,
                    sublabel: member.username,
                    avatarURL: member.avatarUrl,
                    isOnline: member.isOnline
                )
            }
    }

    func traceEvents(for msgId: String) -> [TraceEventDto] {
        liveTraceEvents[msgId] ?? []
    }

    /// Presence and profile frames can arrive in bursts. Coalesce them into one
    /// authoritative member read so @ mentions and sender names heal live.
    private func scheduleMemberRefresh() {
        memberRefreshTask?.cancel()
        memberRefreshTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(250))
            guard let self, !Task.isCancelled else { return }
            await self.refreshMembers()
        }
    }

    func loadOlder() async {
        guard hasMoreBefore, !isLoadingOlder, let api = app?.api,
              let oldest = messages.first(where: { $0.channelSeq != nil }) ?? messages.first else { return }
        isLoadingOlder = true
        defer { isLoadingOlder = false }
        do {
            let response = try await api.listMessages(
                channelId: channel.channelId,
                before: oldest.msgId,
                limit: 50
            )
            let existing = Set(messages.map(\.msgId))
            let older = response.messages.filter { !existing.contains($0.msgId) }
            let merged = sorted(older + messages)
            if merged.count > Self.activeWindowLimit {
                // While reading upward, preserve the currently visible older
                // end and release the far newer tail. `loadLatest()` restores
                // it from the canonical server page when requested.
                messages = Array(merged.prefix(Self.activeWindowLimit))
                hasTrimmedNewer = true
            } else {
                messages = merged
            }
            hasMoreBefore = response.meta?.hasMoreBefore ?? false
            schedulePersist()
        } catch {
            report(error)
        }
    }

    // MARK: Discussions

    func loadDiscussions(query: String = "", append: Bool = false) async {
        if !append { discussionQuery = query }
        guard let api = app?.api, !isLoadingDiscussions else { return }
        isLoadingDiscussions = true
        defer { isLoadingDiscussions = false }
        do {
            let response = try await api.listDiscussions(
                channelId: channel.channelId,
                cursor: append ? discussionNextCursor : nil,
                query: query.trimmingCharacters(in: .whitespacesAndNewlines),
                limit: 30
            )
            let fresh = response.discussions.map { summary in
                var merged = summary
                merged.root = preservingClaimProjection(summary.root)
                return merged
            }
            discussions = append ? discussions + fresh : fresh
            discussionNextCursor = response.meta.nextCursor
        } catch {
            report(error)
        }
    }

    func selectDiscussion(_ rootId: String) async {
        guard let api = app?.api else { return }
        selectedDiscussionId = rootId
        UserDefaults.standard.set(rootId, forKey: discussionSelectionKey)
        isCreatingDiscussion = false
        isLoadingDiscussion = true
        defer { isLoadingDiscussion = false }
        do {
            let response = try await api.discussion(
                channelId: channel.channelId,
                rootMessageId: rootId
            )
            guard selectedDiscussionId == rootId else { return }
            selectedDiscussionRoot = withResolvedSender(preservingClaimProjection(response.root))
            discussionReplies = response.replies.map { withResolvedSender(preservingClaimProjection($0)) }
            discussionHasMoreBefore = response.meta.hasMoreBefore
        } catch {
            guard selectedDiscussionId == rootId else { return }
            selectedDiscussionRoot = nil
            discussionReplies = []
            report(error)
        }
    }

    func startDiscussion() {
        resetDiscussionSelection(creating: true)
    }

    func closeDiscussion() {
        resetDiscussionSelection(creating: false)
    }

    private func resetDiscussionSelection(creating: Bool) {
        selectedDiscussionId = nil
        selectedDiscussionRoot = nil
        discussionReplies = []
        discussionHasMoreBefore = false
        isCreatingDiscussion = creating
        replyTo = nil
    }

    func loadMoreDiscussions(query: String = "") async {
        guard discussionNextCursor != nil else { return }
        await loadDiscussions(query: query, append: true)
    }

    func loadOlderDiscussionReplies() async {
        guard discussionHasMoreBefore,
              !isLoadingOlderDiscussionReplies,
              let api = app?.api,
              let rootId = selectedDiscussionId,
              let first = discussionReplies.first
        else { return }
        isLoadingOlderDiscussionReplies = true
        defer { isLoadingOlderDiscussionReplies = false }
        do {
            let response = try await api.discussion(
                channelId: channel.channelId,
                rootMessageId: rootId,
                before: first.msgId
            )
            let existing = Set(discussionReplies.map(\.msgId))
            discussionReplies = response.replies.filter { !existing.contains($0.msgId) }
                .map { withResolvedSender(preservingClaimProjection($0)) } + discussionReplies
            discussionHasMoreBefore = response.meta.hasMoreBefore
        } catch {
            report(error)
        }
    }

    private func scheduleDiscussionRefresh() {
        guard channel.isDiscuss else { return }
        discussionRefreshTask?.cancel()
        discussionRefreshTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(250))
            guard let self, !Task.isCancelled else { return }
            let selected = self.selectedDiscussionId
            await self.loadDiscussions(query: self.discussionQuery)
            if let selected { await self.selectDiscussion(selected) }
        }
    }

    var rememberedDiscussionId: String? {
        UserDefaults.standard.string(forKey: discussionSelectionKey)
    }

    private var discussionSelectionKey: String {
        "cheers.lastDiscussion.\(channel.channelId)"
    }

    /// Replace the active window with context surrounding a search result.
    /// The selected result is supplied by the search response itself; the two
    /// cursor reads fetch its nearest older and newer neighbours.
    func loadAround(_ target: MessageDto) async {
        guard let api = app?.api else { return }
        if messages.contains(where: { $0.msgId == target.msgId }) { return }

        isLoading = true
        defer { isLoading = false }
        do {
            async let olderTask = api.listMessages(
                channelId: channel.channelId,
                before: target.msgId,
                limit: 24
            )
            async let newerTask = api.listMessages(
                channelId: channel.channelId,
                after: target.msgId,
                limit: 25
            )
            let (older, newer) = try await (olderTask, newerTask)
            let window = older.messages + [target] + newer.messages
            messages = sorted(window.map { withResolvedSender(preservingClaimProjection($0)) })
            hasMoreBefore = older.meta?.hasMore ?? false
            hasTrimmedNewer = newer.meta?.hasMore ?? false
            highestSeq = max(highestSeq, messages.compactMap(\.channelSeq).max() ?? 0)
            schedulePersist()
        } catch {
            report(error)
        }
    }

    /// Replaces an older paging window with the authoritative newest page.
    /// This avoids retaining an unbounded local transcript just to support a
    /// return-to-bottom gesture.
    func loadLatest() async {
        guard !isLoading, let api = app?.api else { return }
        isLoading = true
        defer { isLoading = false }
        do {
            let response = try await api.listMessages(channelId: channel.channelId, limit: 50)
            messages = sorted(response.messages.map { withResolvedSender(preservingClaimProjection($0)) })
            hasMoreBefore = response.meta?.hasMoreBefore ?? false
            hasTrimmedNewer = false
            highestSeq = messages.compactMap(\.channelSeq).max() ?? highestSeq
            forceBottomTick += 1
            markRead()
            schedulePersist()
        } catch {
            report(error)
        }
    }

    /// Heal any gap after (re)subscribe using the highest seen channel_seq —
    /// same contract as the web client. In-flight guard: a warm loadInitial and
    /// the subscribe ack can both request a catch-up back to back; one suffices.
    @ObservationIgnored private var isCatchingUp = false

    private func catchUp() async {
        guard loadedOnce, highestSeq > 0, !isCatchingUp, let api = app?.api else { return }
        isCatchingUp = true
        defer { isCatchingUp = false }
        do {
            let response = try await api.listMessages(
                channelId: channel.channelId,
                sinceSeq: highestSeq,
                limit: 200
            )
            if response.meta?.hasMoreAfter == true {
                // More was missed than one page holds. Appending this page would
                // leave a hole between it and the newest rows; jump to the latest
                // page instead (older history stays reachable via loadOlder).
                await loadLatest()
                return
            }
            guard !response.messages.isEmpty else { return }
            for message in response.messages {
                upsert(message)
            }
            markRead()
        } catch {
            // Non-fatal; next reconnect retries.
        }
    }

    // MARK: Reply and mentions

    /// Add a channel member to the current draft and bring the composer into
    /// focus through its existing prefill signal. This never sends a message.
    func mentionSender(of message: MessageDto) {
        guard let senderId = message.senderId,
              senderId != app?.session?.userId,
              let candidate = mentionPool.first(where: { $0.id == senderId })
        else { return }

        composerPrefillMention = candidate
        composerPrefillTick += 1
    }

    /// Start a reply under `message`. Same bottom composer as a normal send —
    /// only defaults are copied: session, `@bot`, and source message context.
    func beginReply(to message: MessageDto) {
        replyTo = message

        var bot: MessageDto?
        if message.isBot {
            bot = message
        } else {
            let pool: [MessageDto]
            if channel.isDiscuss, let root = selectedDiscussionRoot {
                pool = MessageTree.mergeDiscussion(
                    root: root,
                    replies: discussionReplies,
                    live: messages
                )
            } else {
                pool = messages
            }
            let botKids = pool
                .filter {
                    $0.replyToMsgId == message.msgId
                        && $0.isBot
                        && $0.isDeleted != true
                }
                .sorted { ($0.channelSeq ?? 0) < ($1.channelSeq ?? 0) }
            bot = botKids.last
        }

        if let bot {
            selectedSessionId = MessageTree.messageSessionId(bot)
            if let candidate = mentionPool.first(where: { $0.id == bot.senderId }) {
                composerPrefillMention = candidate
                composerPrefillTick += 1
            }
        }

        if let seq = message.channelSeq {
            addContext(ResourceContextItem(
                id: "msg:\(seq)",
                verb: "channel.messages.by-seq",
                params: [
                    "min_seq": .number(Double(seq)),
                    "max_seq": .number(Double(seq)),
                ],
                label: message.senderName.map { "Reply to \($0)" } ?? "Message #\(seq)",
                kind: "message", messageSeq: seq
            ))
        }
    }

    // MARK: Sending

    /// An API value retains the identity that began the operation. Late
    /// results must never update a model after its account or server changes.
    private func matchesSubmissionIdentity(_ api: APIClient) -> Bool {
        guard let account = api.accountId else { return false }
        return app?.session?.userId == account && app?.baseURL == api.baseURL
    }

    @discardableResult
    func send(draft: String? = nil) async -> Bool {
        let interval = chatPerformanceSignposter.beginInterval("SendMessage")
        defer { chatPerformanceSignposter.endInterval("SendMessage", interval) }
        guard !isSending, let api = app?.api else { return false }
        let submitted = draft ?? composerText
        let text = submitted.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return false }
        composerText = submitted
        let submittedFiles = Set(pendingFiles)
        let submittedContext = Set(pendingContext)
        let submittedMentions = Set(pickedMentions)
        let submittedReplyID = replyTo?.msgId
        isSending = true
        defer { isSending = false }
        // Only keep mentions whose "@label" token still survives in the text,
        // then split them: real members → mention_ids, group tokens →
        // mention_names (the server expands @all/@bots/… into members).
        let survivors = pickedMentions.filter { text.contains("@\($0.label)") }
        var seen = Set<String>()
        let ids = survivors.filter { $0.kind != .group && seen.insert($0.id).inserted }.map(\.id)
        seen.removeAll()
        let names = survivors.filter { $0.kind == .group && seen.insert($0.id).inserted }.map(\.id)
        do {
            let sent = try await api.sendMessage(
                channelId: channel.channelId,
                SendMessageRequest(
                    content: text,
                    replyToMsgId: replyTo?.msgId ?? (
                        channel.isDiscuss && !isCreatingDiscussion
                            ? selectedDiscussionRoot?.msgId
                            : nil
                    ),
                    fileIds: pendingFiles.isEmpty ? nil : pendingFiles.map(\.fileId),
                    mentionIds: ids.isEmpty ? nil : ids,
                    mentionNames: names.isEmpty ? nil : names,
                    sessionId: selectedSessionId,
                    contextBundle: contextBundle,
                    localDraftText: submitted
                )
            )
            guard matchesSubmissionIdentity(api) else { return false }
            pendingSubmission = nil; errorMessage = nil
            let receipt = ConfirmedDraft(text: submitted)
            receipt.apply(to: &composerText)
            confirmedDraft = receipt
            pickedMentions.removeAll { submittedMentions.contains($0) }
            if replyTo?.msgId == submittedReplyID { replyTo = nil }
            pendingFiles.removeAll { submittedFiles.contains($0) }
            pendingContext.removeAll { submittedContext.contains($0) }
            upsert(sent)
            if channel.isDiscuss {
                if isCreatingDiscussion {
                    isCreatingDiscussion = false
                    await selectDiscussion(sent.msgId)
                }
                await loadDiscussions()
            }
            forceBottomTick += 1
            return true
        } catch APIError.aiConsentRequired(let disclosures) {
            let pending = try? await api.pendingSubmission(channelId: channel.channelId)
            guard matchesSubmissionIdentity(api) else { return false }
            pendingSubmission = pending
            // The message was refused, not sent: keep the draft and ask; the
            // consent sheet's Allow resends it via grantPendingAIConsentAndRetry.
            pendingAIConsent = disclosures
            errorMessage = nil
            return false
        } catch {
            let pending = try? await api.pendingSubmission(channelId: channel.channelId)
            guard matchesSubmissionIdentity(api) else { return false }
            pendingSubmission = pending
            report(error)
            return false
        }
    }

    var pendingSubmissionDescription: String {
        switch pendingSubmission?.terminalCode {
        case "SUBMISSION_DELETED": return "The original message was deleted. Review the draft before sending again."
        case "SUBMISSION_EXPIRED": return "This send has expired. Review the draft before sending again."
        case "IDEMPOTENCY_CONFLICT": return "The saved send conflicts with the server receipt. Keep it for review."
        default:
            if let refusal = pendingSubmission?.rejection { return refusal.message }
            return pendingSubmission?.receipt == nil
            ? "Send not confirmed. Check the original send before sending again."
            : "Message committed. Check to load its confirmed content."
        }
    }

    func recoverPendingSubmission(reviewed: Bool = false) async {
        guard !isSending, let api = app?.api else { return }
        isSending = true
        defer { isSending = false }
        do {
            let pending = try await api.pendingSubmission(channelId: channel.channelId)
            guard matchesSubmissionIdentity(api) else { return }
            guard let saved = pending else {
                pendingSubmission = nil; return
            }
            pendingSubmission = saved
            guard let sent = try await api.recoverSubmission(channelId: channel.channelId, reviewed: reviewed, expectedID: saved.id),
                  app?.session?.userId == saved.scope.account, app?.baseURL?.absoluteString == saved.scope.server else { return }
            let confirmation = ConfirmedDraft(text: saved.originalText ?? "")
            confirmation.apply(to: &composerText); confirmedDraft = confirmation
            if let request = try? CheersChatV2SendMessageRequest(jsonUTF8Data: saved.request) {
                pendingFiles.removeAll { request.fileIds.contains($0.fileId) }
                if replyTo?.msgId == request.replyToMsgID { replyTo = nil }
                pickedMentions.removeAll { request.mentionIds.contains($0.id) || request.mentionNames.contains($0.id) }
                pendingContext.removeAll { item in
                    var params = item.params
                    if params["channel_id"] == nil { params["channel_id"] = .string(channel.channelId) }
                    let wire = ResourceContextWireItem(verb: item.verb, params: params, label: item.label, kind: item.kind, messageSeq: item.messageSeq)
                    let raw = try? wire.encodedParamsJSON()
                    return request.contextRefs.contains { $0.read.verb == item.verb && $0.read.paramsJson == raw && $0.label == item.label }
                }
            }
            pendingSubmission = nil; errorMessage = nil; upsert(sent)
            if channel.isDiscuss { await loadDiscussions() }
            forceBottomTick += 1
        } catch APIError.aiConsentRequired(let disclosures) {
            let pending = try? await api.pendingSubmission(channelId: channel.channelId)
            guard matchesSubmissionIdentity(api) else { return }
            pendingAIConsent = disclosures
            if composerText.isEmpty, let text = pendingSubmission?.originalText {
                composerText = text; composerPrefillTick += 1
            }
            pendingSubmission = pending
        } catch {
            let pending = try? await api.pendingSubmission(channelId: channel.channelId)
            guard matchesSubmissionIdentity(api) else { return }
            pendingSubmission = pending
            report(error)
        }
    }

    func dismissTerminalSubmission() async {
        guard let api = app?.api else { return }
        do {
            try await api.dismissTerminalSubmission(channelId: channel.channelId)
            if composerText.isEmpty, let text = pendingSubmission?.originalText { composerText = text; composerPrefillTick += 1 }
            pendingSubmission = nil; errorMessage = nil
        } catch { report(error) }
    }

    /// Follow-ups for the turn the current user just triggered, unless dismissed.
    var activeSuggestions: (msgId: String, questions: [SuggestedQuestion])? {
        guard let active = SuggestedQuestion.active(in: messages, currentUserId: app?.session?.userId),
              active.msgId != dismissedSuggestionMsgId else { return nil }
        return active
    }

    func useSuggestion(_ question: SuggestedQuestion) {
        composerText = question.displayText
        composerPrefillMention = nil
        composerPrefillTick += 1
    }

    func dismissSuggestions(msgId: String) {
        dismissedSuggestionMsgId = msgId
    }

    func addPendingFile(_ file: MessageFileRef) {
        guard !pendingFiles.contains(where: { $0.fileId == file.fileId }) else { return }
        pendingFiles.append(file)
    }

    func addContext(_ item: ResourceContextItem) {
        guard !pendingContext.contains(where: { $0.id == item.id }) else { return }
        pendingContext.append(item)
    }

    private var contextBundle: ResourceContextBundle? {
        guard !pendingContext.isEmpty else { return nil }
        return ResourceContextBundle(
            origin: "human",
            items: pendingContext.map { item in
                var params = item.params
                if params["channel_id"] == nil { params["channel_id"] = .string(channel.channelId) }
                return ResourceContextWireItem(
                    verb: item.verb, params: params, label: item.label, kind: item.kind, messageSeq: item.messageSeq
                )
            }
        )
    }

    func markRead() {
        guard let api = app?.api else { return }
        let channelId = channel.channelId
        Task {
            try? await api.markRead(channelId: channelId)
        }
    }

    func stopTurn(msgId: String) async {
        guard let api = app?.api else { return }
        do {
            try await api.cancelMessage(channelId: channel.channelId, msgId: msgId)
        } catch {
            report(error)
        }
    }

    func refreshTaskClaims() async {
        guard let api = app?.api else { return }
        do {
            pendingTaskClaims = try await api.listTaskClaims(
                channelId: channel.channelId, status: "pending"
            )
        } catch {
            // Polling is best-effort; an explicit action reports its own error.
        }
    }

    /// Commands and events update existing message snapshots through one path.
    /// They neither insert timeline rows nor alter scroll/read state.
    func applyTaskClaimUpdate(_ update: TaskClaimUpdate) {
        guard update.channelId == channel.channelId else { return }
        patchLoadedMessages { TaskClaimProjection.applying(update, to: $0) }
        if update.status != "pending" {
            pendingTaskClaims.removeAll { $0.claimId == update.claimId }
        }
    }

    func resolveTaskClaim(claimId: String, decision: String) async throws {
        guard let app, let api = app.api else { throw APIError.unauthorized }
        let userId = app.session?.userId
        let result = try await api.resolveTaskClaim(
            channelId: channel.channelId, claimId: claimId, decision: decision
        )
        guard app.api?.baseURL == api.baseURL, app.session?.userId == userId else {
            throw CancellationError()
        }
        applyTaskClaimUpdate(result)
    }

    private var knownClaimMessages: [MessageDto] {
        messages + discussionReplies + [selectedDiscussionRoot].compactMap { $0 }
            + discussions.map(\.root)
    }

    private func preservingClaimProjection(_ incoming: MessageDto) -> MessageDto {
        guard incoming.msgType == "task_claim_confirmation" else { return incoming }
        return knownClaimMessages.reduce(incoming) {
            TaskClaimProjection.preservingNewerMetadata(in: $0, previous: $1)
        }
    }

    private func patchLoadedMessages(_ patch: (MessageDto) -> MessageDto) {
        var changed = false
        func project(_ message: MessageDto) -> MessageDto {
            let projected = preservingClaimProjection(patch(message))
            changed = changed || projected != message
            return projected
        }
        messages = messages.map(project)
        discussionReplies = discussionReplies.map(project)
        selectedDiscussionRoot = selectedDiscussionRoot.map(project)
        discussions = discussions.map { summary in
            var projected = summary
            projected.root = project(summary.root)
            return projected
        }
        if changed { schedulePersist() }
    }

    /// since_seq catch-up cannot discover edits to old confirmation metadata.
    /// Re-read only loaded, unfinished cards, with bounded existing history reads.
    private func scheduleClaimRevalidation() {
        claimRevalidationTask?.cancel()
        guard let app, let api = app.api, let attachment = listenerId else { return }
        let userId = app.session?.userId
        var seen = Set<String>()
        let candidates = knownClaimMessages.filter {
            TaskClaimProjection.needsRevalidation($0) && seen.insert($0.msgId).inserted
        }
        guard !candidates.isEmpty else { return }
        let channelId = channel.channelId
        claimRevalidationTask = Task { [weak self] in
            await withTaskGroup(of: MessageDto?.self) { group in
                var iterator = candidates.makeIterator()
                func enqueue(_ candidate: MessageDto) {
                    group.addTask {
                        guard !Task.isCancelled, let seq = candidate.channelSeq else { return nil }
                        let response = try? await api.listMessages(
                            channelId: channelId, sinceSeq: seq - 1, limit: 1
                        )
                        // Empty or different results are not evidence of deletion.
                        return response?.messages.first {
                            $0.msgId == candidate.msgId && $0.channelId == channelId
                        }
                    }
                }
                for _ in 0..<3 {
                    if let candidate = iterator.next() { enqueue(candidate) }
                }
                while let snapshot = await group.next() {
                    guard !Task.isCancelled, let self,
                          self.listenerId == attachment,
                          app.api?.baseURL == api.baseURL, app.session?.userId == userId
                    else { group.cancelAll(); return }
                    if let snapshot {
                        self.patchLoadedMessages { TaskClaimProjection.applyingSnapshot(snapshot, to: $0) }
                    }
                    if let candidate = iterator.next() { enqueue(candidate) }
                }
            }
        }
    }

    func resolveTaskClaim(_ claim: TaskClaimDto, decision: String) async {
        guard app?.api != nil, taskClaimBusyId == nil else { return }
        taskClaimBusyId = claim.claimId
        defer { taskClaimBusyId = nil }
        do {
            try await resolveTaskClaim(claimId: claim.claimId, decision: decision)
        } catch {
            report(error)
            await refreshTaskClaims()
        }
    }

    func cancelTaskClaim(_ claim: TaskClaimDto) async {
        guard let api = app?.api, taskClaimBusyId == nil else { return }
        taskClaimBusyId = claim.claimId
        defer { taskClaimBusyId = nil }
        do {
            let result = try await api.cancelTaskClaim(channelId: channel.channelId, claimId: claim.claimId)
            guard app?.api?.baseURL == api.baseURL, app?.token == api.token else { return }
            applyTaskClaimUpdate(result)
        } catch {
            report(error)
            await refreshTaskClaims()
        }
    }

    var canManageTaskClaims: Bool {
        let global = app?.session?.role ?? ""
        if global == "admin" || global == "system_admin" { return true }
        guard let me = app?.session?.userId else { return false }
        let role = channelMembers.first {
            $0.memberType == "user" && $0.memberId == me
        }?.role
        return role == "owner" || role == "admin"
    }

    private func startTaskClaimPolling() {
        taskClaimPoll?.cancel()
        taskClaimPoll = Task { [weak self] in
            guard let self else { return }
            await self.refreshTaskClaims()
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(10))
                guard !Task.isCancelled else { return }
                await self.refreshTaskClaims()
            }
        }
    }

    // MARK: Socket events

    private func handle(_ event: SocketEvent) {
        switch event {
        case .connected:
            // Re-assert our subscription: the socket drops a channel from its
            // replay set after a subscription_error. The server treats repeat
            // subscribes as idempotent.
            app?.socket.subscribe(channelId: channel.channelId)
            scheduleMemberRefresh()
        case .subscribed(let channelId) where channelId == channel.channelId:
            Task { await recoverPendingSubmission() }
            if channel.isDiscuss {
                scheduleDiscussionRefresh()
                scheduleClaimRevalidation()
            } else {
                Task {
                    await catchUp()
                    scheduleClaimRevalidation()
                }
            }
        case .message(let channelId, let message) where channelId == channel.channelId:
            upsert(message)
            followBottomTick += 1
            if message.senderId != app?.session?.userId {
                markRead()
            }
            if message.msgType == "task_claim_confirmation" {
                Task { await refreshTaskClaims() }
            }
            scheduleDiscussionRefresh()
        case .messageStream(let channelId, let msgId, let delta) where channelId == channel.channelId:
            if let index = messages.firstIndex(where: { $0.msgId == msgId }) {
                messages[index].content += delta
                followBottomTick += 1
            }
        case .messageDone(let channelId, let message) where channelId == channel.channelId:
            upsert(message)
            followBottomTick += 1
            markRead()
            scheduleDiscussionRefresh()
        case .botTrace(let channelId, let payload) where channelId == channel.channelId:
            upsertTrace(payload)
        case .presence(let channelId, _) where channelId == channel.channelId:
            scheduleMemberRefresh()
        case .memberUpdated(let channelId, _) where channelId == channel.channelId:
            scheduleMemberRefresh()
        case .messageDeleted(let channelId, let msgId) where channelId == channel.channelId:
            messages.removeAll { $0.msgId == msgId }
            if let store = app?.messageStore {
                Task { await store.delete(msgId: msgId) }
            }
            scheduleDiscussionRefresh()
        case .botUnavailable(let channelId, let botId, let placeholderMsgId) where channelId == channel.channelId:
            // The server already deleted the placeholder; without this the
            // "thinking…" bubble stays forever (and in the cache).
            messages.removeAll { $0.msgId == placeholderMsgId }
            liveTraceEvents[placeholderMsgId] = nil
            if let store = app?.messageStore {
                Task { await store.delete(msgId: placeholderMsgId) }
            }
            let botName = channelMembers.first { $0.memberId == botId }?.displayName ?? "This bot"
            errorMessage = "\(botName) is offline and couldn't receive your message."
        case .subscriptionDenied(let channelId, let code, _) where channelId == channel.channelId:
            errorMessage = code == "PERMISSION_DENIED"
                ? "You no longer have access to this channel."
                : "Live updates for this channel stopped. Reopen it to try again."
        case .contentDataUpdated(let channelId, let msgId, let contentData) where channelId == channel.channelId:
            patchLoadedMessages { message in
                guard message.msgId == msgId else { return message }
                var updated = message
                updated.contentData = contentData
                return updated
            }
        case .fileTranscribed(let channelId, let fileId, let status, let summary) where channelId == channel.channelId:
            patchLoadedMessages { message in
                guard message.files?.contains(where: { $0.fileId == fileId }) == true else { return message }
                var updated = message
                updated.files = message.files?.map { file in
                    guard file.fileId == fileId else { return file }
                    var patched = file
                    patched.transcriptStatus = status
                    patched.summary = summary ?? file.summary
                    return patched
                }
                return updated
            }
        case .taskClaimCreated(let channelId) where channelId == channel.channelId:
            Task { await refreshTaskClaims() }
        case .taskClaimUpdated(let update) where update.channelId == channel.channelId:
            applyTaskClaimUpdate(update)
        default:
            break
        }
    }

    private func upsertTrace(_ event: TraceEventDto) {
        liveTraceEvents[event.msgId] = TraceEventContract.coalesce(
            liveTraceEvents[event.msgId] ?? [],
            [event]
        )
        traceRevision &+= 1
    }

    // MARK: Ordering

    private func upsert(_ message: MessageDto) {
        if let seq = message.channelSeq {
            highestSeq = max(highestSeq, seq)
        }
        if let index = messages.firstIndex(where: { $0.msgId == message.msgId }) {
            var merged = preservingClaimProjection(message)
            // message_done frames omit created_at — keep the placeholder's stamp.
            if merged.createdAt == nil {
                merged.createdAt = messages[index].createdAt
            }
            // Live frames omit sender_name — keep the known one, else resolve
            // from the member map.
            if merged.senderName == nil {
                merged.senderName = messages[index].senderName
            }
            messages[index] = withResolvedSender(merged)
            messages = boundedActiveWindow(sorted(messages))
        } else {
            var incoming = preservingClaimProjection(message)
            if incoming.createdAt == nil {
                incoming.createdAt = TimeFormat.iso.string(from: Date())
            }
            messages = boundedActiveWindow(sorted(messages + [withResolvedSender(incoming)]))
        }
        schedulePersist()
    }

    private func boundedActiveWindow(_ sortedMessages: [MessageDto]) -> [MessageDto] {
        guard sortedMessages.count > Self.activeWindowLimit else { return sortedMessages }
        if hasTrimmedNewer {
            // An older-history reading window is active; preserve its range
            // until the user explicitly returns to the latest server page.
            return Array(sortedMessages.prefix(Self.activeWindowLimit))
        }
        // Live traffic at the bottom keeps the newest window and leaves older
        // rows reachable through the existing `before` pagination contract.
        hasMoreBefore = true
        return Array(sortedMessages.suffix(Self.activeWindowLimit))
    }

    /// Fills a missing `sender_name` from the channel-member map.
    private func withResolvedSender(_ message: MessageDto) -> MessageDto {
        guard message.senderName == nil, let senderId = message.senderId,
              let name = memberNames[senderId] else { return message }
        var resolved = message
        resolved.senderName = name
        return resolved
    }

    private func sorted(_ items: [MessageDto]) -> [MessageDto] {
        // Stable sort: decorate with the original index as tie-break.
        items.enumerated().sorted { lhs, rhs in
            let (li, lm) = lhs
            let (ri, rm) = rhs
            switch (lm.channelSeq, rm.channelSeq) {
            case let (l?, r?):
                return l == r ? li < ri : l < r
            case (_?, nil):
                return true   // in-flight (nil seq) messages sort last
            case (nil, _?):
                return false
            case (nil, nil):
                return li < ri
            }
        }.map(\.1)
    }

    private func report(_ error: Error) {
        if error is CancellationError { return }
        if let urlError = error as? URLError, urlError.code == .cancelled { return }
        if let apiError = error as? APIError,
           case .transport(let underlying) = apiError,
           (underlying is CancellationError
               || (underlying as? URLError)?.code == .cancelled) {
            return
        }
        errorMessage = error.localizedDescription
    }
}

/// Two consecutive sends of identical text still need distinct acknowledgements.
struct ConfirmedDraft: Equatable {
    private let id = UUID()
    let text: String

    func apply(to liveText: inout String) {
        if liveText == text { liveText = "" }
    }
}

import SwiftUI

/// Name, purpose, visibility, and the danger zone. Editing is gated on the same
/// client-derived `canManage` as the members sheet; the server enforces it again.
struct ChannelSettingsSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(ShellModel.self) private var shell
    @Environment(\.dismiss) private var dismiss
    let channel: ChannelDto

    @State private var name = ""
    @State private var purpose = ""
    @State private var isPublic = true
    @State private var members: [ChannelMemberDto] = []
    @State private var isSaving = false
    @State private var savedNotice = false
    @State private var errorText: String?
    @State private var confirmDelete = false
    @State private var confirmLeave = false
    @State private var avatarURL: URL?
    @State private var isUploadingAvatar = false

    private var myRole: String? {
        guard let me = app.session?.userId else { return nil }
        return members.first { $0.memberType == "user" && $0.memberId == me }?.role
    }

    private var isGlobalAdmin: Bool {
        let role = app.session?.role ?? ""
        return role == "system_admin" || role == "admin"
    }

    private var canManage: Bool { isGlobalAdmin || myRole == "owner" || myRole == "admin" }

    private var dirty: Bool {
        name.trimmingCharacters(in: .whitespaces) != channel.name
            || purpose != (channel.purpose ?? "")
            || isPublic != (channel.channelType == "public")
    }

    var body: some View {
        SheetScaffold(title: "Channel settings") {
            Form {
                if let errorText {
                    Section {
                        Label(errorText, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(Theme.danger)
                    }
                }
                if !channel.isDM && canManage {
                    Section {
                        VStack(spacing: Theme.space1) {
                            EditableAvatarView(
                                seedId: channel.channelId,
                                name: name.isEmpty ? channel.name : name,
                                size: 68,
                                imageURL: avatarURL,
                                isUploading: isUploadingAvatar,
                                onError: { errorText = $0 }
                            ) { jpeg in
                                await uploadAvatar(jpeg: jpeg)
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Theme.space1)
                    }
                    .listRowBackground(Color.clear)
                }

                Section("General") {
                    LabeledContent("Name") {
                        TextField("channel-name", text: $name)
                            .multilineTextAlignment(.trailing)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .disabled(!canManage)
                    }
                    LabeledContent("Purpose") {
                        TextField("What this channel is for", text: $purpose, axis: .vertical)
                            .lineLimit(1...4)
                            .multilineTextAlignment(.trailing)
                            .disabled(!canManage)
                    }
                    if canManage && (channel.purpose?.isEmpty == false) && purpose.isEmpty {
                        Text("Clearing the purpose isn't supported by the server — it will keep the previous text.")
                            .foregroundStyle(.secondary)
                    }
                }

                if canManage && !channel.isDM {
                    Section {
                        Toggle("Public channel", isOn: $isPublic)
                    }
                        .helpExplanation("Anyone in the workspace can join. Invite links require this.")
                }

                if !channel.isDM {
                    Section {
                        dangerZone
                    } header: {
                        Text("Channel access")
                    }
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    CheersContentActionButton(action: .done) { dismiss() }
                }
                if canManage {
                    ToolbarItem(placement: .confirmationAction) {
                        CheersButton(
                            title: savedNotice ? "Saved" : "Save",
                            variant: .plain,
                            isLoading: isSaving,
                            isDisabled: !dirty || name.trimmingCharacters(in: .whitespaces).isEmpty
                        ) { Task { await save() } }
                    }
                }
            }
        }
        .task {
            name = channel.name
            avatarURL = app.resolveServerResourceURL(channel.avatarUrl)
            purpose = channel.purpose ?? ""
            isPublic = channel.channelType == "public"
            if let api = app.api {
                members = (try? await api.listMembers(channelId: channel.channelId)) ?? []
            }
        }
    }

    @ViewBuilder
    private var dangerZone: some View {
        Group {
            if myRole != nil {
                CheersButton(title: "Leave channel", systemImage: "rectangle.portrait.and.arrow.right", variant: .plain) {
                    confirmLeave = true
                }
                .confirmationDialog("Leave #\(channel.name)?",
                                    isPresented: $confirmLeave, titleVisibility: .visible) {
                    CheersConfirmationButton(title: "Leave", role: .destructive) { Task { await leave() } }
                    CheersConfirmationButton(title: "Cancel", role: .cancel) {}
                }
            }
            if canManage {
                CheersButton(title: "Delete channel", systemImage: "trash", variant: .destructive) {
                    confirmDelete = true
                }
                .confirmationDialog("Delete #\(channel.name)? Messages and membership are gone for good.",
                                    isPresented: $confirmDelete, titleVisibility: .visible) {
                    CheersConfirmationButton(title: "Delete channel", role: .destructive) { Task { await deleteChannel() } }
                    CheersConfirmationButton(title: "Cancel", role: .cancel) {}
                }
            }
        }
    }

    // MARK: Actions

    private func save() async {
        guard let api = app.api else { return }
        isSaving = true
        defer { isSaving = false }
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        var update = ChannelUpdateRequest()
        if trimmed != channel.name { update.name = trimmed }
        if purpose != (channel.purpose ?? ""), !purpose.isEmpty { update.purpose = purpose }
        if isPublic != (channel.channelType == "public") { update.channelType = isPublic ? "public" : "private" }
        do {
            let updated = try await api.updateChannel(channelId: channel.channelId, update)
            shell.replaceCurrentChannel(updated)
            errorText = nil
            savedNotice = true
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func deleteChannel() async {
        guard let api = app.api else { return }
        do {
            try await api.deleteChannel(channelId: channel.channelId)
            shell.clearCurrentChannel(ifMatching: channel.channelId)
            dismiss()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func uploadAvatar(jpeg: Data) async {
        guard let api = app.api else { return }
        isUploadingAvatar = true
        defer { isUploadingAvatar = false }
        do {
            let url = try await api.uploadChannelAvatar(channelId: channel.channelId, data: jpeg, contentType: "image/jpeg")
            avatarURL = app.resolveServerResourceURL(url)
            if let refreshed = try? await api.getChannel(channelId: channel.channelId) {
                shell.replaceCurrentChannel(refreshed)
            }
            errorText = nil
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func leave() async {
        guard let api = app.api else { return }
        do {
            try await api.leaveChannel(channelId: channel.channelId)
            shell.clearCurrentChannel(ifMatching: channel.channelId)
            dismiss()
        } catch {
            errorText = (error as? APIError)?.errorDescription ?? error.localizedDescription
        }
    }
}

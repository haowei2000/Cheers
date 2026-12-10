import PhotosUI
import SwiftUI

/// Circular avatar: optional remote image, else initials with the deterministic
/// color hash shared with the web client (`frontend/src/lib/format.ts`).
struct AvatarView: View {
    let seedId: String
    let name: String?
    var size: CGFloat = 44
    /// Neutral (grayscale) fill instead of the identity-hash color. Used on the
    /// chat page to keep it to a two-color palette (accent + neutral).
    var monochrome: Bool = false
    var imageURL: URL? = nil

    private var resolvedImageURL: URL? {
        guard let imageURL else { return nil }
        if imageURL.scheme != nil { return imageURL }
        return AppModel.resolveServerResourceURL(imageURL.relativeString)
    }

    var body: some View {
        ZStack {
            Circle()
                .fill(monochrome ? Theme.bgSelected : Theme.avatarColor(for: seedId))
            if let resolvedImageURL {
                AsyncImage(url: resolvedImageURL) { phase in
                    switch phase {
                    case .success(let image):
                        image.resizable().scaledToFill()
                    default:
                        initialsLabel
                    }
                }
                .clipShape(Circle())
            } else {
                initialsLabel
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    private var initialsLabel: some View {
        Text(Theme.initials(name))
            .font(.system(size: size * 0.36, weight: .semibold))
            .foregroundStyle(monochrome ? Theme.textSecondary : .white)
    }
}

/// Group channels show their uploaded avatar, falling back to the familiar hash tile.
struct ChannelAvatarView: View {
    let channel: ChannelDto
    var size: CGFloat = 44

    var body: some View {
        if channel.isDM {
            AvatarView(seedId: channel.channelId, name: channel.displayName, size: size)
        } else if let avatarURL = AppModel.resolveServerResourceURL(channel.avatarUrl) {
            AvatarView(seedId: channel.channelId, name: channel.name, size: size, imageURL: avatarURL)
        } else {
            ZStack {
                Circle()
                    .fill(Theme.avatarColor(for: channel.channelId).opacity(0.85))
                Image(systemName: "number")
                    .font(.system(size: size * 0.4, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.95))
            }
            .frame(width: size, height: size)
            .accessibilityHidden(true)
        }
    }
}

/// Apple HIG-aligned editable avatar: tap the avatar itself (with a subtle
/// camera badge) to pick and upload a new photo instead of a separate text button.
struct EditableAvatarView: View {
    let seedId: String
    let name: String?
    var size: CGFloat = 72
    var imageURL: URL? = nil
    var isEnabled: Bool = true
    var isUploading: Bool = false
    var onError: ((String) -> Void)? = nil
    let onSelectJPEG: (Data) async -> Void

    @State private var pickerItem: PhotosPickerItem?

    var body: some View {
        Group {
            if isEnabled {
                PhotosPicker(selection: $pickerItem, matching: .images) {
                    avatarWithBadge
                }
                .buttonStyle(.plain)
                .disabled(isUploading)
                .accessibilityLabel(isUploading ? "Uploading photo" : "Change photo")
                .accessibilityHint("Opens photo library")
            } else {
                AvatarView(seedId: seedId, name: name, size: size, imageURL: imageURL)
            }
        }
        .onChange(of: pickerItem) { _, item in
            guard let item else { return }
            Task {
                defer { pickerItem = nil }
                do {
                    guard let jpeg = try await item.avatarJPEGData() else {
                        onError?(String(localized: "Could not read the selected photo."))
                        return
                    }
                    await onSelectJPEG(jpeg)
                } catch {
                    onError?((error as? APIError)?.errorDescription ?? error.localizedDescription)
                }
            }
        }
    }

    private var avatarWithBadge: some View {
        ZStack(alignment: .bottomTrailing) {
            AvatarView(seedId: seedId, name: name, size: size, imageURL: imageURL)
                .opacity(isUploading ? 0.6 : 1)

            ZStack {
                Circle()
                    .fill(Theme.bgSurface)
                    .frame(width: badgeSize, height: badgeSize)
                    .overlay(Circle().stroke(Theme.border, lineWidth: 1))
                if isUploading {
                    ProgressView()
                        .controlSize(.mini)
                } else {
                    Image(systemName: "camera.fill")
                        .font(.system(size: badgeSize * 0.44, weight: .semibold))
                        .foregroundStyle(Theme.textPrimary)
                }
            }
            .offset(x: 2, y: 2)
        }
        .contentShape(Circle())
    }

    private var badgeSize: CGFloat {
        max(22, size * 0.34)
    }
}

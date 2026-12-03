import SwiftUI

#if DEBUG
/// Layer 6 (Dev Preview): 7-layer UI Pyramid Gallery for iOS.
/// Lets engineers verify Foundations, Primitives, Components, Patterns, and Templates
/// across light/dark mode, Dynamic Type sizes, and 44pt HIG touch targets.
struct UiPyramidGalleryView: View {
    @State private var password = "secret-password"
    @State private var showBanner = true

    var body: some View {
        NavigationStack {
            List {
                Section("1. Foundations") {
                    HStack(spacing: Theme.space2) {
                        colorSwatch("App", Theme.bgApp)
                        colorSwatch("Surface", Theme.bgSurface)
                        colorSwatch("Accent", Theme.accent)
                        colorSwatch("Online", Theme.online)
                        colorSwatch("Warning", Theme.warning)
                        colorSwatch("Danger", Theme.danger)
                    }
                    LabeledContent("Touch Floor", value: "\(Int(Theme.hitMin)) pt")
                    LabeledContent("Corner Radius", value: "\(Int(Theme.cornerRadius)) pt")
                }

                Section("2. Primitives") {
                    VStack(alignment: .leading, spacing: Theme.space2) {
                        HStack(spacing: Theme.space2) {
                            CheersButton(title: "Primary", variant: .primary) {}
                            CheersButton(title: "Secondary", variant: .secondary) {}
                            CheersButton(title: "Delete", variant: .destructive) {}
                        }
                        HStack(spacing: Theme.space2) {
                            CheersBadge(text: "Active", tone: .accent)
                            CheersBadge(text: "Online", tone: .success)
                            CheersBadge(text: "Warning", tone: .warning)
                            CheersBadge(text: "Blocked", tone: .danger)
                        }
                        CheersSecureField(title: "Password", text: $password)
                    }
                    .padding(.vertical, Theme.space1)
                }

                Section("3. Components") {
                    CheersEntityItem(
                        row: CheersItemRow(
                            title: "Codex Helper",
                            subtitle: "@codex_helper · Ready in Cheers.develop",
                            leading: AnyView(AvatarView(seedId: "codex", name: "Codex Helper", size: Theme.avatarList)),
                            trailing: AnyView(CheersBadge(text: "Online", tone: .success))
                        )
                    )
                    CheersNavigationItem(
                        row: CheersItemRow(
                            title: "Approvals & Access",
                            subtitle: "Manage approvers and event policies"
                        )
                    )
                    CheersOperationsItem(
                        row: CheersItemRow(
                            title: "Incoming Friend Request",
                            subtitle: "@alex_chen",
                            actions: AnyView(HStack(spacing: Theme.space2) {
                                CheersButton(title: "Accept", variant: .primary) {}
                                CheersButton(title: "Decline", variant: .secondary) {}
                            })
                        )
                    )
                    if showBanner {
                        CheersBanner(
                            severity: .warning,
                            message: "Preview banner with dismiss action.",
                            onDismiss: { showBanner = false }
                        )
                    }
                }

                Section("4. Patterns") {
                    CheersInlineConfirm(
                        triggerTitle: "Delete Stack",
                        confirmPrompt: "Delete?",
                        confirmTitle: "Delete"
                    ) {}
                }

                Section("5. Templates") {
                    CheersNavigationItem(
                        row: CheersItemRow(
                            title: "CheersAuthFormTemplate",
                            subtitle: "Centered scrollable auth container with Dynamic Type spacing"
                        )
                    )
                    CheersNavigationItem(
                        row: CheersItemRow(
                            title: "CheersSettingsListTemplate",
                            subtitle: "Inset-grouped settings shell with top CheersBanner slot"
                        )
                    )
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle("UI Pyramid")
            .navigationBarTitleDisplayMode(.inline)
        }
    }

    private func colorSwatch(_ name: String, _ color: Color) -> some View {
        VStack(spacing: 4) {
            RoundedRectangle(cornerRadius: Theme.cornerRadius)
                .fill(color)
                .frame(width: 32, height: 24)
                .overlay(RoundedRectangle(cornerRadius: Theme.cornerRadius).stroke(Theme.border, lineWidth: 1))
            Text(name)
                .font(.caption2)
                .foregroundStyle(Theme.textSecondary)
        }
    }
}

#Preview {
    UiPyramidGalleryView()
}
#endif

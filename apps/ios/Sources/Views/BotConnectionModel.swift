import Foundation
import Observation

enum PairingPhase: Equatable {
    case waiting, expired, unavailable, connecting, standby, online, offline

    static func resolve(_ list: PairingHosts, botId: String, hostId: String, expired: Bool,
                        previous: Self = .waiting) -> Self {
        guard list.botId == botId else { return .unavailable }
        guard let host = list.hosts.first(where: { $0.hostId == hostId }) else {
            switch list.pairingState {
            case .pending: return expired ? .expired : .waiting
            case .expired: return .expired
            default: return .unavailable
            }
        }
        guard host.revokedAt == nil, host.lifecycle == nil || host.lifecycle == .active else { return .unavailable }
        switch host.status {
        case .pending: return expired ? .expired : .waiting
        case .standby: return .standby
        case .active: return previous.activePhase(online: host.online)
        case .disabled, .unknown: return .unavailable
        }
    }

    // Either socket sets connected_at. Only a complete bridge proves a past connection.
    private func activePhase(online: Bool) -> Self {
        if online { return .online }
        return self == .online || self == .offline ? .offline : .connecting
    }

    struct Progress {
        private(set) var phase: PairingPhase = .waiting
        private(set) var checkFailed = false

        mutating func update(_ list: PairingHosts?, botId: String, hostId: String, expired: Bool) {
            checkFailed = list == nil
            if let list {
                phase = .resolve(list, botId: botId, hostId: hostId, expired: expired, previous: phase)
            }
        }
    }

    /// A closed sheet keeps no secret. Fleet can resume tracking by ID, but
    /// only the original sheet knows the one-time code's expiry.
    @MainActor
    static func monitor(_ api: APIClient, botId: String, hostId: String, expires: Date?, pairingId: String? = nil,
                        initial: Progress = Progress(), receive: (Progress) -> Void) async {
        var progress = initial
        while !Task.isCancelled {
            let list = try? await api.pairingHosts(botId: botId, pairingId: pairingId)
            guard !Task.isCancelled else { return }
            progress.update(list, botId: botId, hostId: hostId, expired: expires.map { $0 <= Date() } ?? false)
            receive(progress)
            if progress.phase == .unavailable || progress.phase == .expired { return }
            try? await Task.sleep(for: .seconds(3))
        }
    }
}

/// One instance per setup panel. Switching bot, agent or method destroys the
/// panel, so delayed responses cannot put an old code in the next session.
@MainActor @Observable
final class BotConnectionModel {
    struct Pairing {
        let code: HostPairingDto
        let expires: Date
        var progress = PairingPhase.Progress()

        init(_ code: HostPairingDto) {
            self.code = code
            expires = TimeFormat.parse(code.expiresAt) ?? Date().addingTimeInterval(TimeInterval(code.ttlSecs ?? 0))
        }
    }

    private(set) var pairing: Pairing?
    private(set) var busy = false
    private(set) var error: String?
    private(set) var guidance: PairingGuidanceDto?

    func perform(_ operation: () async throws -> Void) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        error = nil
        do {
            try await operation()
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription }
        }
    }

    func prepare(_ api: APIClient, botId: String, agent: AgentType, mode: BotSetupMode) async {
        await perform {
            if mode == .agent { guidance = try await api.pairingGuidance() }
            try Task.checkCancellation()
            let code = try await api.createHost(botId: botId, agentType: agent)
            guard code.botId == botId else { throw URLError(.cannotParseResponse) }
            pairing = Pairing(code)
        }
    }

    func revoke(_ api: APIClient) async {
        guard let code = pairing?.code else { return }
        await perform {
            // Redeeming a code can race cancellation. Never delete an active device.
            try await api.cancelPairing(botId: code.botId, hostId: code.hostId)
            pairing = nil
        }
    }

    func watch(_ api: APIClient, code: HostPairingDto) async {
        guard let initial = pairing else { return }
        await PairingPhase.monitor(api, botId: code.botId, hostId: code.hostId,
                                   expires: initial.expires, pairingId: code.pairingId, initial: initial.progress) { progress in
            guard var current = pairing, current.code.hostId == code.hostId else { return }
            current.progress = progress
            pairing = current
        }
    }
}

enum BotSetupMode { case code, agent }

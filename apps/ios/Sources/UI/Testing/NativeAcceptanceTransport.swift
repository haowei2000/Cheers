#if DEBUG
import Foundation
import CryptoKit
import Security
import Darwin

/// Only the opt-in native acceptance fixture uses this transport. Production
/// networking and system trust remain unchanged. A physical-device session
/// pins the exact temporary leaf and still validates its hostname and lifetime.
enum NativeAcceptanceTransport {
    enum Failure: Error { case invalidEndpoint }

    static func session(root: URL, certificateSHA256: String?) throws -> URLSession {
        guard root.user == nil, root.password == nil, root.query == nil, root.fragment == nil,
              let port = root.port, (1...65535).contains(port), let rawHost = root.host else {
            throw Failure.invalidEndpoint
        }
        let host = rawHost.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 30
        // This fixture reaches only its explicit loopback/private endpoint;
        // never send temporary test credentials through a system HTTP proxy.
        configuration.connectionProxyDictionary = [:]
        if root.scheme == "http", host == "127.0.0.1", certificateSHA256 == nil,
           root.path.isEmpty || root.path == "/" {
            return URLSession(configuration: configuration)
        }
        guard root.scheme == "https", isPrivateAddress(host),
              let pin = certificateSHA256, pin.range(of: "^[0-9a-f]{64}$", options: .regularExpression) != nil,
              root.path.range(of: "^/[0-9a-f]{64}$", options: .regularExpression) != nil else {
            throw Failure.invalidEndpoint
        }
        return URLSession(configuration: configuration,
            delegate: PinnedAcceptanceTrust(host: host, port: port, pin: pin), delegateQueue: nil)
    }

    private static func isPrivateAddress(_ host: String) -> Bool {
        var ipv4 = in_addr()
        if host.withCString({ inet_pton(AF_INET, $0, &ipv4) }) == 1 {
            return withUnsafeBytes(of: ipv4) { bytes in
                bytes[0] == 10 || (bytes[0] == 172 && (16...31).contains(bytes[1]))
                    || (bytes[0] == 192 && bytes[1] == 168)
            }
        }
        var ipv6 = in6_addr()
        return host.withCString({ inet_pton(AF_INET6, $0, &ipv6) }) == 1
            && withUnsafeBytes(of: ipv6) { $0[0] & 0xfe == 0xfc }
    }
}

private final class PinnedAcceptanceTrust: NSObject, URLSessionDelegate, URLSessionTaskDelegate, @unchecked Sendable {
    let host: String
    let port: Int
    let pin: String
    init(host: String, port: Int, pin: String) { self.host = host; self.port = port; self.pin = pin }

    func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
                    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
              challenge.protectionSpace.host.trimmingCharacters(in: CharacterSet(charactersIn: "[]")) == host,
              challenge.protectionSpace.port == port else {
            NSLog("Native acceptance TLS rejected: authentication endpoint mismatch")
            completionHandler(.cancelAuthenticationChallenge, nil); return
        }
        guard let trust = challenge.protectionSpace.serverTrust,
              let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else {
            NSLog("Native acceptance TLS rejected: missing leaf certificate")
            completionHandler(.cancelAuthenticationChallenge, nil); return
        }
        guard SHA256.hash(data: SecCertificateCopyData(leaf) as Data)
                .map({ String(format: "%02x", $0) }).joined() == pin else {
            NSLog("Native acceptance TLS rejected: certificate pin mismatch")
            completionHandler(.cancelAuthenticationChallenge, nil); return
        }
        SecTrustSetNetworkFetchAllowed(trust, false)
        SecTrustSetPolicies(trust, SecPolicyCreateSSL(true, host as CFString))
        SecTrustSetAnchorCertificates(trust, [leaf] as CFArray)
        SecTrustSetAnchorCertificatesOnly(trust, true)
        var error: CFError?
        guard SecTrustEvaluateWithError(trust, &error) else {
            NSLog("Native acceptance TLS rejected: trust policy code %ld", error.map(CFErrorGetCode) ?? 0)
            completionHandler(.cancelAuthenticationChallenge, nil); return
        }
        completionHandler(.useCredential, URLCredential(trust: trust))
    }

    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}
#endif

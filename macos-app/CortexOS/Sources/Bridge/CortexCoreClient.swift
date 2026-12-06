import Foundation
#if canImport(Darwin)
import Darwin
#endif

/// JSON-RPC method names spoken by `cortex-server`.
///
/// Both transports use the same body:
/// `POST /rpc` with `Content-Type: application/json` and a JSON-RPC 2.0 object.
/// Params are objects (never arrays) whose keys match the CodingKeys in `CortexModels`.
/// - Unix socket: `~/.cortex/cortex.sock` (HTTP/1.1 over the socket, `Connection: close`)
/// - Loopback: `http://127.0.0.1:14780/rpc`
/// Method-not-found is JSON-RPC code `-32601`.
public enum CortexRPC {
    public static let ping = "kgb.ping"
    public static let ingestWindowSnapshot = "kgb.ingest.windowSnapshot"
    public static let commitMlxExtraction = "kgb.commit.mlxExtraction"
    public static let search = "kgb.search"
    public static let neighborhood = "kgb.node.neighborhood"
    public static let byVaultPath = "kgb.node.byVaultPath"
    public static let learningPath = "kgb.graph.learningPath"
    public static let knowledgeDebt = "kgb.graph.knowledgeDebt"
    public static let structuralHoles = "kgb.graph.structuralHoles"
    public static let stats = "kgb.graph.stats"
    public static let snapshot = "kgb.graph.snapshot"
    public static let sessionCurrent = "kgb.session.current"
    public static let frontierQueue = "kgb.frontier.queue"
    public static let promote = "kgb.node.promote"
    public static let markMastered = "kgb.node.markMastered"
    public static let dismiss = "kgb.node.dismiss"
    public static let refreshSynthesis = "kgb.node.refreshSynthesis"
    public static let splitAlias = "kgb.node.splitAlias"
    public static let syncVault = "kgb.vault.syncFull"
    public static let exportCanvas = "kgb.vault.exportCanvas"
    public static let exportLearningCanvas = "kgb.graph.exportLearningCanvas"
    public static let forgetSince = "kgb.privacy.forgetSince"
    public static let forgetDomainOrApp = "kgb.privacy.forgetDomainOrApp"
    public static let auditList = "kgb.audit.list"
    public static let auditBlocked = "kgb.audit.blocked"
    public static let pause = "kgb.capture.pause"
    public static let neverCapture = "kgb.capture.never"
    public static let updatePreferences = "kgb.preferences.update"
    public static let modelStatus = "kgb.model.status"
    public static let inspectHighlight = "kgb.hud.inspectHighlight"
    public static let promoteHighlight = "kgb.hud.promoteHighlight"
}

public actor CortexCoreClient {
    public let socketPath: String
    public let httpURL: URL
    public let preferSocket: Bool
    public private(set) var lastTransport: CortexTransport = .none

    private var nextID = 0

    public init(
        socketPath: String = CortexPaths.socketPath,
        httpURL: URL = CortexPaths.rpcURL,
        preferSocket: Bool = true
    ) {
        self.socketPath = socketPath
        self.httpURL = httpURL
        self.preferSocket = preferSocket
    }

    public func ping() async throws -> CoreHealth {
        let data = try await rpc(CortexRPC.ping, EmptyParams(), timeout: 4)
        if let health = try? CortexJSON.decode(RPCResponse<CoreHealth>.self, from: data),
           health.error == nil,
           let result = health.result {
            return result
        }
        if let boxed = try? CortexJSON.decode(RPCResponse<Bool>.self, from: data), let ok = boxed.result {
            if let error = boxed.error {
                throw CortexCoreError.rpc(code: error.code, message: error.message)
            }
            return CoreHealth(ok: ok)
        }
        if let boxed = try? CortexJSON.decode(RPCResponse<String>.self, from: data), let text = boxed.result {
            if let error = boxed.error {
                throw CortexCoreError.rpc(code: error.code, message: error.message)
            }
            return CoreHealth(ok: true, version: text)
        }
        return try decodeResult(CoreHealth.self, from: data, method: CortexRPC.ping)
    }

    public func ingestWindowSnapshot(_ snapshot: WindowSnapshot) async throws -> IngestOutcome {
        try await call(CortexRPC.ingestWindowSnapshot, IngestParams(snapshot: snapshot), timeout: 8)
    }

    public func commitMlxExtraction(_ batch: MlxConceptExtraction) async throws -> [ScoredConcept] {
        try await call(CortexRPC.commitMlxExtraction, CommitParams(batch: batch), timeout: 30)
    }

    public func searchKgb(query: String, filters: SearchFilters = SearchFilters()) async throws -> [NodeRecord] {
        try await call(CortexRPC.search, SearchParams(query: query, filters: filters))
    }

    public func neighborhood(nodeId: String, depth: Int = 1) async throws -> GraphNeighborhood {
        let clamped = min(6, max(1, depth))
        try await call(CortexRPC.neighborhood, NeighborhoodParams(nodeId: nodeId, depth: clamped))
    }

    public func neighborhoodForVaultPath(_ relPath: String) async throws -> GraphNeighborhood {
        try await call(CortexRPC.byVaultPath, VaultPathParams(relPath: relPath))
    }

    public func findLearningPath(targetNodeId: String) async throws -> [NodeRecord] {
        try await call(CortexRPC.learningPath, LearningPathIDParams(targetNodeId: targetNodeId))
    }

    public func findLearningPath(matching name: String) async throws -> [NodeRecord] {
        try await call(CortexRPC.learningPath, LearningPathNameParams(target: name))
    }

    public func knowledgeDebt(limit: Int = 10) async throws -> [KnowledgeDebtItem] {
        try await call(CortexRPC.knowledgeDebt, LimitParams(limit: clamped(limit)))
    }

    public func structuralHoles(limit: Int = 10) async throws -> [BridgeOpportunity] {
        try await call(CortexRPC.structuralHoles, LimitParams(limit: clamped(limit)))
    }

    public func activeSessionPulse() async throws -> SessionPulse {
        try await call(CortexRPC.sessionCurrent, EmptyParams())
    }

    public func frontierQueue(limit: Int = 5) async throws -> [NodeRecord] {
        try await call(CortexRPC.frontierQueue, LimitParams(limit: clamped(limit, max: 50)))
    }

    @discardableResult
    public func promoteNode(nodeId: String, triggerEnrichment: Bool) async throws -> String {
        try await call(
            CortexRPC.promote,
            PromoteParams(nodeId: nodeId, triggerEnrichment: triggerEnrichment),
            as: String.self
        )
    }

    public func markMastered(nodeId: String) async throws {
        try await callVoid(CortexRPC.markMastered, NodeIDParams(nodeId: nodeId))
    }

    public func dismissNode(nodeId: String) async throws {
        try await callVoid(CortexRPC.dismiss, NodeIDParams(nodeId: nodeId))
    }

    @discardableResult
    public func refreshSynthesis(nodeId: String) async throws -> String {
        try await call(CortexRPC.refreshSynthesis, NodeIDParams(nodeId: nodeId), as: String.self)
    }

    public func splitMergedAlias(aliasId: String) async throws -> NodeRecord {
        try await call(CortexRPC.splitAlias, AliasParams(aliasId: aliasId))
    }

    public func syncObsidianVaultFull() async throws -> VaultSyncStats {
        try await call(CortexRPC.syncVault, EmptyParams(), timeout: 120)
    }

    @discardableResult
    public func exportSessionCanvas(sessionId: String) async throws -> String {
        try await call(CortexRPC.exportCanvas, SessionParams(sessionId: sessionId), as: String.self, timeout: 45)
    }

    @discardableResult
    public func exportLearningCanvas(targetNodeId: String) async throws -> String {
        try await call(
            CortexRPC.exportLearningCanvas,
            LearningPathIDParams(targetNodeId: targetNodeId),
            as: String.self,
            timeout: 45
        )
    }

    public func forgetSince(sinceEpochMs: Int64) async throws -> ForgetStats {
        try await call(CortexRPC.forgetSince, ForgetSinceParams(sinceEpochMs: sinceEpochMs))
    }

    public func forgetDomainOrApp(identifier: String) async throws -> ForgetStats {
        try await call(CortexRPC.forgetDomainOrApp, IdentifierParams(identifier: identifier))
    }

    public func listOutboundAudit(limit: Int = 50, offset: Int = 0) async throws -> [AuditEntryRecord] {
        try await call(
            CortexRPC.auditList,
            AuditParams(limit: clamped(limit), offset: max(0, offset))
        )
    }

    public func listBlockedCaptures(limit: Int = 50) async throws -> [BlockedCaptureRecord] {
        try await call(CortexRPC.auditBlocked, LimitParams(limit: clamped(limit)))
    }

    public func graphStats() async throws -> GraphStats {
        try await call(CortexRPC.stats, EmptyParams())
    }

    public func fullGraphSnapshot(nodeLimit: Int? = 250) async throws -> FullGraphSnapshot {
        try await call(CortexRPC.snapshot, SnapshotParams(nodeLimit: nodeLimit), timeout: 30)
    }

    public func setPause(untilEpochMs: Int64?) async throws {
        try await callVoid(CortexRPC.pause, PauseParams(untilEpochMs: untilEpochMs))
    }

    public func neverCapture(bundleId: String?, domain: String?) async throws {
        try await callVoid(CortexRPC.neverCapture, NeverParams(bundleId: bundleId, domain: domain))
    }

    @discardableResult
    public func updatePreferences(_ preferences: CortexPreferences) async throws -> CortexPreferences {
        let data = try await rpc(CortexRPC.updatePreferences, PreferencesParams(preferences: preferences))
        if let response = try? CortexJSON.decode(RPCResponse<CortexPreferences>.self, from: data) {
            if let error = response.error {
                throw CortexCoreError.rpc(code: error.code, message: error.message)
            }
            if let result = response.result {
                return result
            }
            return preferences
        }
        let ack = try CortexJSON.decode(RPCAck.self, from: data)
        if let error = ack.error {
            throw CortexCoreError.rpc(code: error.code, message: error.message)
        }
        return preferences
    }

    public func modelStatus() async throws -> ModelDownloadStatus {
        try await call(CortexRPC.modelStatus, EmptyParams(), timeout: 8)
    }

    public func inspectHighlight(text: String, snapshot: WindowSnapshot? = nil) async throws -> [NodeRecord] {
        do {
            return try await call(CortexRPC.inspectHighlight, HighlightParams(text: text, snapshot: snapshot))
        } catch let error as CortexCoreError where error.isMethodNotFound {
            return try await searchKgb(query: text, filters: SearchFilters(limit: 5))
        }
    }

    @discardableResult
    public func promoteHighlight(text: String) async throws -> String {
        do {
            return try await call(CortexRPC.promoteHighlight, HighlightParams(text: text, snapshot: nil), as: String.self)
        } catch let error as CortexCoreError where error.isMethodNotFound {
            let matches = try await searchKgb(query: text, filters: SearchFilters(limit: 1))
            guard let first = matches.first else {
                throw CortexCoreError.rpc(code: -32601, message: "No knowledge-graph node matches that highlight.")
            }
            return try await promoteNode(nodeId: first.nodeId, triggerEnrichment: true)
        }
    }

    // MARK: RPC

    private func call<P: Encodable, R: Decodable>(
        _ method: String,
        _ params: P,
        as type: R.Type = R.self,
        timeout: TimeInterval = 12
    ) async throws -> R {
        let data = try await rpc(method, params, timeout: timeout)
        return try decodeResult(type, from: data, method: method)
    }

    private func callVoid<P: Encodable>(_ method: String, _ params: P, timeout: TimeInterval = 12) async throws {
        let data = try await rpc(method, params, timeout: timeout)
        let ack: RPCAck
        do {
            ack = try CortexJSON.decode(RPCAck.self, from: data)
        } catch {
            let snippet = String(data: data.prefix(240), encoding: .utf8) ?? ""
            throw CortexCoreError.invalidResponse("\(method) \(snippet)")
        }
        if let error = ack.error {
            throw CortexCoreError.rpc(code: error.code, message: error.message)
        }
    }

    private func decodeResult<R: Decodable>(_ type: R.Type, from data: Data, method: String) throws -> R {
        let response: RPCResponse<R>
        do {
            response = try CortexJSON.decode(RPCResponse<R>.self, from: data)
        } catch {
            let snippet = String(data: data.prefix(280), encoding: .utf8) ?? ""
            throw CortexCoreError.invalidResponse("\(method) \(error.localizedDescription) \(snippet)")
        }
        if let error = response.error {
            throw CortexCoreError.rpc(code: error.code, message: error.message)
        }
        guard let result = response.result else {
            throw CortexCoreError.invalidResponse("\(method) returned an empty result.")
        }
        return result
    }

    private func rpc<P: Encodable>(_ method: String, _ params: P, timeout: TimeInterval) async throws -> Data {
        nextID += 1
        let body: Data
        do {
            body = try CortexJSON.encode(RPCRequest(id: nextID, method: method, params: params))
        } catch {
            throw CortexCoreError.encoding(error.localizedDescription)
        }
        let (status, data) = try await transport(body: body, timeout: timeout)
        guard (200...299).contains(status) else {
            if let ack = try? CortexJSON.decode(RPCAck.self, from: data), let error = ack.error {
                throw CortexCoreError.rpc(code: error.code, message: error.message)
            }
            let text = String(data: data.prefix(240), encoding: .utf8) ?? ""
            throw CortexCoreError.unreachable("HTTP \(status). \(text)")
        }
        return data
    }

    private func transport(body: Data, timeout: TimeInterval) async throws -> (Int, Data) {
        var socketError: Error?
        if preferSocket && FileManager.default.fileExists(atPath: socketPath) {
            do {
                let response = try await unixPost(body: body, timeout: timeout)
                lastTransport = .unixSocket
                return response
            } catch {
                socketError = error
            }
        }
        do {
            let response = try await httpPost(body: body, timeout: timeout)
            lastTransport = .loopbackHTTP
            return response
        } catch {
            if let socketError {
                let socketText = (socketError as? LocalizedError)?.errorDescription ?? socketError.localizedDescription
                let httpText = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                throw CortexCoreError.unreachable("Socket: \(socketText) HTTP: \(httpText)")
            }
            throw error
        }
    }

    private func assertLoopback() throws {
        let host = httpURL.host?.lowercased() ?? ""
        guard host == "127.0.0.1" || host == "localhost" || host == "::1" else {
            throw CortexCoreError.unreachable("Refusing a non-loopback core URL.")
        }
    }

    private func httpPost(body: Data, timeout: TimeInterval) async throws -> (Int, Data) {
        try assertLoopback()
        var request = URLRequest(url: httpURL)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("CortexOS/0.1", forHTTPHeaderField: "User-Agent")
        request.httpBody = body
        request.timeoutInterval = timeout
        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            let status = (response as? HTTPURLResponse)?.statusCode ?? -1
            return (status, data)
        } catch let error as CortexCoreError {
            throw error
        } catch let error as URLError where error.code == .timedOut {
            throw CortexCoreError.timedOut
        } catch {
            throw CortexCoreError.unreachable(error.localizedDescription)
        }
    }

    private func unixPost(body: Data, timeout: TimeInterval) async throws -> (Int, Data) {
        let path = socketPath
        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let response = try UnixHTTP.post(socketPath: path, body: body, timeout: timeout)
                    continuation.resume(returning: response)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private func clamped(_ limit: Int, max: Int = 200) -> Int {
        min(max, Swift.max(0, limit))
    }
}

// MARK: - JSON-RPC envelopes

private struct RPCRequest<P: Encodable>: Encodable {
    var jsonrpc: String = "2.0"
    var id: Int
    var method: String
    var params: P
}

private struct RPCErrorBody: Decodable, Sendable {
    var code: Int
    var message: String
}

private struct RPCResponse<R: Decodable>: Decodable {
    var result: R?
    var error: RPCErrorBody?
}

private struct RPCAck: Decodable {
    var error: RPCErrorBody?
}

private struct EmptyParams: Encodable {}

private struct IngestParams: Encodable {
    var snapshot: WindowSnapshot
}

private struct CommitParams: Encodable {
    var batch: MlxConceptExtraction
}

private struct SearchParams: Encodable {
    var query: String
    var filters: SearchFilters
}

private struct NeighborhoodParams: Encodable {
    var nodeId: String
    var depth: Int
    private enum CodingKeys: String, CodingKey {
        case nodeId = "node_id"
        case depth
    }
}

private struct VaultPathParams: Encodable {
    var relPath: String
    private enum CodingKeys: String, CodingKey {
        case relPath = "rel_path"
    }
}

private struct LearningPathIDParams: Encodable {
    var targetNodeId: String
    private enum CodingKeys: String, CodingKey {
        case targetNodeId = "target_node_id"
    }
}

private struct LearningPathNameParams: Encodable {
    var target: String
}

private struct LimitParams: Encodable {
    var limit: Int
}

private struct PromoteParams: Encodable {
    var nodeId: String
    var triggerEnrichment: Bool
    private enum CodingKeys: String, CodingKey {
        case nodeId = "node_id"
        case triggerEnrichment = "trigger_enrichment"
    }
}

private struct NodeIDParams: Encodable {
    var nodeId: String
    private enum CodingKeys: String, CodingKey {
        case nodeId = "node_id"
    }
}

private struct AliasParams: Encodable {
    var aliasId: String
    private enum CodingKeys: String, CodingKey {
        case aliasId = "alias_id"
    }
}

private struct SessionParams: Encodable {
    var sessionId: String
    private enum CodingKeys: String, CodingKey {
        case sessionId = "session_id"
    }
}

private struct ForgetSinceParams: Encodable {
    var sinceEpochMs: Int64
    private enum CodingKeys: String, CodingKey {
        case sinceEpochMs = "since_epoch_ms"
    }
}

private struct IdentifierParams: Encodable {
    var identifier: String
}

private struct AuditParams: Encodable {
    var limit: Int
    var offset: Int
}

private struct PauseParams: Encodable {
    var untilEpochMs: Int64?
    private enum CodingKeys: String, CodingKey {
        case untilEpochMs = "until_epoch_ms"
    }
}

private struct NeverParams: Encodable {
    var bundleId: String?
    var domain: String?
    private enum CodingKeys: String, CodingKey {
        case bundleId = "bundle_id"
        case domain
    }
}

private struct PreferencesParams: Encodable {
    var preferences: CortexPreferences
}

private struct HighlightParams: Encodable {
    var text: String
    var snapshot: WindowSnapshot?
}

private struct SnapshotParams: Encodable {
    var nodeLimit: Int?
    private enum CodingKeys: String, CodingKey {
        case nodeLimit = "node_limit"
    }
}

// MARK: - HTTP over a Unix socket

private enum UnixHTTP {
    static func post(socketPath: String, body: Data, timeout: TimeInterval) throws -> (Int, Data) {
        #if canImport(Darwin)
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        if fd < 0 {
            throw CortexCoreError.unreachable("socket() failed (\(errno)).")
        }
        defer { _ = Darwin.close(fd) }

        let descriptorFlags = Darwin.fcntl(fd, F_GETFD)
        if descriptorFlags >= 0 {
            _ = Darwin.fcntl(fd, F_SETFD, descriptorFlags | FD_CLOEXEC)
        }
        let statusFlags = Darwin.fcntl(fd, F_GETFL)
        guard statusFlags >= 0 else {
            throw CortexCoreError.unreachable("fcntl(F_GETFL) failed.")
        }
        guard Darwin.fcntl(fd, F_SETFL, statusFlags | O_NONBLOCK) >= 0 else {
            throw CortexCoreError.unreachable("Failed to set the socket non-blocking.")
        }

        var address = sockaddr_un()
        try writePath(socketPath, into: &address)
        let connectResult = withUnsafePointer(to: &address) { pointer -> Int32 in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sock in
                Darwin.connect(fd, sock, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        if connectResult != 0 {
            let errorNumber = errno
            if errorNumber != EINPROGRESS {
                throw CortexCoreError.unreachable("Socket connect failed (\(errorNumber)).")
            }
        }

        let deadline = Date().addingTimeInterval(timeout)
        if connectResult != 0 {
            try wait(fd, events: POLLOUT, deadline: deadline)
            var soError: Int32 = 0
            var soLength = socklen_t(MemoryLayout<Int32>.size)
            let got = withUnsafeMutablePointer(to: &soError) { pointer in
                getsockopt(fd, SOL_SOCKET, SO_ERROR, UnsafeMutableRawPointer(pointer), &soLength)
            }
            if got != 0 || soError != 0 {
                throw CortexCoreError.unreachable("Socket connect failed (\(soError)).")
            }
        }

        try writeAll(fd, requestData(body: body), deadline: deadline)
        let payload = try readHTTP(fd, deadline: deadline)
        return payload
        #else
        _ = socketPath
        _ = body
        _ = timeout
        throw CortexCoreError.unreachable("Unix sockets are only available on Darwin.")
        #endif
    }

    #if canImport(Darwin)
    private static func requestData(body: Data) -> Data {
        let header = [
            "POST /rpc HTTP/1.1",
            "Host: 127.0.0.1",
            "Content-Type: application/json",
            "Accept: application/json",
            "User-Agent: CortexOS/0.1",
            "Content-Length: \(body.count)",
            "Connection: close",
            "",
            ""
        ].joined(separator: "\r\n")
        var data = Data(header.utf8)
        data.append(body)
        return data
    }

    private static func writePath(_ path: String, into address: inout sockaddr_un) throws {
        address.sun_family = sa_family_t(AF_UNIX)
        address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        let bytes = Array(path.utf8)
        let capacity = 104
        guard bytes.count < capacity else {
            throw CortexCoreError.unreachable("Socket path is too long.")
        }
        withUnsafeMutablePointer(to: &address.sun_path) { tuple in
            tuple.withMemoryRebound(to: UInt8.self, capacity: capacity) { buffer in
                for index in 0..<capacity {
                    buffer[index] = 0
                }
                for (index, byte) in bytes.enumerated() {
                    buffer[index] = byte
                }
            }
        }
    }

    private static func wait(_ fd: Int32, events: Int32, deadline: Date) throws {
        while true {
            let remaining = deadline.timeIntervalSinceNow
            if remaining <= 0 {
                throw CortexCoreError.timedOut
            }
            var pollFd = pollfd(fd: fd, events: Int16(events), revents: 0)
            let milliseconds = Int32(min(remaining * 1000, 60_000))
            let result = poll(&pollFd, 1, milliseconds)
            if result == 0 {
                throw CortexCoreError.timedOut
            }
            if result < 0 {
                if errno == EINTR { continue }
                throw CortexCoreError.unreachable("poll failed (\(errno)).")
            }
            let revents = Int32(pollFd.revents)
            if revents & events != 0 {
                return
            }
            if revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
                throw CortexCoreError.unreachable("Socket closed while waiting.")
            }
        }
    }

    private static func writeAll(_ fd: Int32, _ data: Data, deadline: Date) throws {
        let bytes = [UInt8](data)
        var sent = 0
        while sent < bytes.count {
            try wait(fd, events: POLLOUT, deadline: deadline)
            let wrote = bytes.withUnsafeBytes { raw -> Int in
                guard let base = raw.bindMemory(to: UInt8.self).baseAddress else { return -1 }
                return Darwin.write(fd, base.advanced(by: sent), bytes.count - sent)
            }
            if wrote < 0 {
                if errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK { continue }
                throw CortexCoreError.unreachable("Socket write failed (\(errno)).")
            }
            if wrote == 0 {
                throw CortexCoreError.unreachable("Socket write returned no bytes.")
            }
            sent += wrote
        }
    }

    private static func readSome(_ fd: Int32, deadline: Date) throws -> [UInt8]? {
        try wait(fd, events: POLLIN, deadline: deadline)
        var buffer = [UInt8](repeating: 0, count: 16_384)
        let count = Darwin.read(fd, &buffer, buffer.count)
        if count < 0 {
            if errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK {
                return []
            }
            throw CortexCoreError.unreachable("Socket read failed (\(errno)).")
        }
        if count == 0 {
            return nil
        }
        return Array(buffer.prefix(count))
    }

    private static func readHTTP(_ fd: Int32, deadline: Date) throws -> (Int, Data) {
        var bytes: [UInt8] = []
        let limit = 80_000_000
        while bytes.count < limit {
            if let complete = completeResponse(bytes, eof: false) {
                return complete
            }
            guard let chunk = try readSome(fd, deadline: deadline) else {
                if let complete = completeResponse(bytes, eof: true) {
                    return complete
                }
                throw CortexCoreError.invalidResponse("The core closed the socket before a full HTTP response.")
            }
            if chunk.isEmpty {
                continue
            }
            bytes.append(contentsOf: chunk)
        }
        throw CortexCoreError.invalidResponse("The core response exceeded 80 MB.")
    }

    private static func completeResponse(_ bytes: [UInt8], eof: Bool) -> (Int, Data)? {
        guard let headerEnd = indexOfHeaderEnd(bytes) else {
            return nil
        }
        let headerText = String(decoding: bytes[..<headerEnd], as: UTF8.self)
        let lines = headerText.components(separatedBy: "\r\n")
        let status = statusCode(lines.first ?? "")
        let headers = parseHeaders(lines.dropFirst())
        let bodyStart = headerEnd + 4
        if headers["transfer-encoding"]?.contains("chunked") == true {
            let raw = Array(bytes.dropFirst(bodyStart))
            switch decodeChunked(raw) {
            case .needMore:
                return nil
            case .done(let body):
                return (status, body)
            }
        }
        if let lengthText = headers["content-length"], let length = Int(lengthText) {
            guard bytes.count >= bodyStart + length else {
                return nil
            }
            return (status, Data(bytes[bodyStart..<(bodyStart + length)]))
        }
        if eof {
            return (status, Data(bytes.dropFirst(bodyStart)))
        }
        return nil
    }

    private static func statusCode(_ line: String) -> Int {
        let parts = line.split(separator: " ")
        guard parts.count > 1, let code = Int(parts[1]) else { return -1 }
        return code
    }

    private static func parseHeaders<S: Sequence>(_ lines: S) -> [String: String] where S.Element == String {
        var headers: [String: String] = [:]
        for line in lines where line.contains(":") {
            let pieces = line.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false)
            guard pieces.count == 2 else { continue }
            let name = pieces[0].trimmingCharacters(in: .whitespaces).lowercased()
            let value = pieces[1].trimmingCharacters(in: .whitespaces)
            headers[name] = value
        }
        return headers
    }

    private static func indexOfHeaderEnd(_ bytes: [UInt8]) -> Int? {
        guard bytes.count >= 4 else { return nil }
        var index = 0
        while index + 3 < bytes.count {
            if bytes[index] == 13 && bytes[index + 1] == 10 && bytes[index + 2] == 13 && bytes[index + 3] == 10 {
                return index
            }
            index += 1
        }
        return nil
    }

    private enum ChunkBody {
        case needMore
        case done(Data)
    }

    private static func decodeChunked(_ bytes: [UInt8]) -> ChunkBody {
        var index = 0
        var output: [UInt8] = []
        while index < bytes.count {
            guard let lineEnd = bytes[index...].firstIndex(of: 10) else {
                return .needMore
            }
            var line = Array(bytes[index..<lineEnd])
            if line.last == 13 { line.removeLast() }
            index = lineEnd + 1
            let text = String(decoding: line, as: UTF8.self)
            let hex = text.split(separator: ";").first.map(String.init) ?? ""
            guard let size = Int(hex.trimmingCharacters(in: .whitespaces), radix: 16) else {
                return .needMore
            }
            if size == 0 {
                return .done(Data(output))
            }
            guard index + size <= bytes.count else {
                return .needMore
            }
            output.append(contentsOf: bytes[index..<(index + size)])
            index += size
            if index < bytes.count && bytes[index] == 13 { index += 1 }
            if index < bytes.count && bytes[index] == 10 { index += 1 }
        }
        return .needMore
    }
    #endif
}

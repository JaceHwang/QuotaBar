import Foundation

public struct JSONRPCSequencer: Sendable {
    private var nextID = 1

    public init() {}

    public mutating func nextRequestID() -> Int {
        defer { nextID += 1 }
        return nextID
    }
}

public struct LineBuffer: Sendable {
    private var storage = Data()

    public init() {}

    public mutating func append(_ data: Data) -> [String] {
        storage.append(data)
        var lines: [String] = []

        while let newline = storage.firstIndex(of: 0x0A) {
            var lineData = storage[..<newline]
            storage.removeSubrange(...newline)
            if lineData.last == 0x0D {
                lineData = lineData.dropLast()
            }
            if let line = String(data: lineData, encoding: .utf8), !line.isEmpty {
                lines.append(line)
            }
        }

        return lines
    }
}

public protocol LineTransport: Sendable {
    var lines: AsyncStream<String> { get }
    func start() async throws
    func send(line: String) async throws
    func stop() async
}

public enum LineTransportError: Error, Equatable, Sendable {
    case alreadyStarted
    case notStarted
    case invalidLine
}

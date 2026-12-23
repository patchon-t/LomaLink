import XCTest
@testable import LomaProbe

private let thai = "สวัสดีครับ 🐬👨‍👩‍👧"

/// เครื่องอีกฝั่ง ใช้แกนกลาง Rust ตัวจริง
private final class Other: LomaListener, @unchecked Sendable {
    private let lock = NSLock()
    private var texts: [String] = []
    private(set) var node: LomaNode!

    init() throws {
        node = try LomaNode.start(identity: generateIdentity(), pod: Data(), name: "Ubuntu", listener: Relay(self))
    }

    var received: [String] { lock.withLock { texts } }
    func onClipboard(text: String) { lock.withLock { texts.append(text) } }
    func onPodChanged(pod: Data) {}
    func onPeersChanged() {}
}

private final class Relay: LomaListener, @unchecked Sendable {
    weak var target: Other?
    init(_ target: Other) { self.target = target }
    func onClipboard(text: String) { target?.onClipboard(text: text) }
    func onPodChanged(pod: Data) {}
    func onPeersChanged() {}
}

@MainActor
final class LomaProbeTests: XCTestCase {
    private var other: Other!

    override func setUp() async throws { other = try Other() }

    override func tearDown() async throws { other = nil }

    private func until(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<800 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("timed out: \(what)")
    }

    private func report(_ what: String, since start: ContinuousClock.Instant) {
        print("PROBE \(what): \((ContinuousClock.now - start).formatted(.units(allowed: [.milliseconds])))")
    }

    /// จับคู่แล้วปิด ให้เหมือนแอปไม่ได้เปิดอยู่
    private func pairThenClose(_ loma: Loma) async throws {
        try loma.open()
        let name = try await loma.join(other.node.invite())
        XCTAssertEqual(name, "Ubuntu")
        try await until("connected") { loma.peers.contains(where: \.connected) }
        loma.close()
        try await until("closed") { self.other.node.peers().allSatisfy { !$0.connected } }
    }

    func testSyncsBothWaysWhileOpen() async throws {
        let store = Store(name: "test-open")
        store.erase()
        defer { store.erase() }
        let loma = Loma(store: store)
        try loma.open()
        defer { loma.close() }
        _ = try await loma.join(other.node.invite())

        var start = ContinuousClock.now
        try await loma.send(thai)
        try await until("other received") { self.other.received.last == thai }
        start = .now
        _ = other.node.copied(text: "ตอบ " + thai, sensitive: false)
        try await until("received") { loma.received == "ตอบ " + thai }
        report("receive while open", since: start)

        _ = other.node.copied(text: "รหัสผ่าน", sensitive: true)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(loma.received, "ตอบ " + thai)
    }

    func testShortcutsWorkFromClosedApp() async throws {
        let store = Store()
        try XCTSkipIf(!store.pod.isEmpty, "ไม่ทับการจับคู่จริง")
        defer { store.erase() }
        try await pairThenClose(.shared)

        let start = ContinuousClock.now
        async let sending: Void = { _ = try await SendIntent(text: thai).perform() }()
        try await until("shortcut sent") { self.other.received.last == thai }
        report("send shortcut from closed", since: start)
        try await sending
        try await until("closed again") { self.other.node.peers().allSatisfy { !$0.connected } }

        _ = other.node.copied(text: "จาก Ubuntu " + thai, sensitive: false)
        let asked = ContinuousClock.now
        let result = try await ReceiveIntent().perform()
        XCTAssertEqual(result.value, "จาก Ubuntu " + thai)
        report("receive shortcut from closed", since: asked)
    }

    func testShortcutSaysWhenNotPaired() async throws {
        let store = Store(name: "test-unpaired")
        defer { store.erase() }
        do {
            try await Loma(store: store).send(thai)
            XCTFail("must fail")
        } catch LomaFailure.notPaired {}
    }

    func testIdentityIsKept() throws {
        let store = Store(name: "test-identity")
        store.erase()
        defer { store.erase() }
        XCTAssertEqual(try store.identity(), try store.identity())
    }
}

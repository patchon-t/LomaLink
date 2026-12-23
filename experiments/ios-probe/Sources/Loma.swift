import Foundation
import UIKit

enum LomaFailure: Error, CustomLocalizedStringResourceConvertible {
    case notPaired, unreachable, nothing, tooLarge

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .notPaired: "ยังไม่ได้จับคู่กับเครื่องอื่น เปิดแอป Loma เพื่อสแกน QR"
        case .unreachable: "ต่อเครื่องของคุณไม่ได้ เช็กว่าอยู่ Wi-Fi เดียวกัน"
        case .nothing: "ไม่มีข้อความ"
        case .tooLarge: "ข้อความยาวเกิน 256 KB"
        }
    }
}

/// ต่อเฉพาะตอนใช้งาน เพราะ iOS พักแอปหลังออกจากหน้าจอ ห้ามเขียนเนื้อหาคลิปบอร์ดลง log
@MainActor
final class Loma: ObservableObject {
    static let shared = Loma()

    @Published private(set) var peers: [Peer] = []
    @Published private(set) var received: String?

    private let store: Store
    private var node: LomaNode?
    private var users = 0

    init(store: Store = Store()) { self.store = store }

    /// นับผู้ใช้ เพื่อให้หน้าจอกับคำสั่งลัดใช้การเชื่อมต่อเดียวกันได้
    func open() throws {
        if node == nil {
            received = nil
            let listener = Listener(owner: self, store: store)
            node = try LomaNode.start(
                identity: store.identity(), pod: store.pod, name: UIDevice.current.name, listener: listener)
            refresh()
        }
        users += 1
    }

    func close() {
        users = max(0, users - 1)
        guard users == 0 else { return }
        node = nil
        peers = []
    }

    func join(_ code: String) async throws -> String {
        guard let node else { throw LomaFailure.unreachable }
        return try await Task.detached { try node.join(code: code) }.value
    }

    func remove(_ peer: Peer) { _ = node?.removePeer(id: peer.id) }

    func send(_ text: String) async throws {
        try open()
        defer { close() }
        guard let node else { throw LomaFailure.unreachable }
        guard !node.peers().isEmpty else { throw LomaFailure.notPaired }
        switch node.copied(text: text, sensitive: false) {
        case .shared, .duplicate: break
        case .empty, .sensitive: throw LomaFailure.nothing
        case .tooLarge: throw LomaFailure.tooLarge
        }
        try await waitUntil { self.peers.contains(where: \.connected) }
        // โปรโตคอลยังไม่มีการยืนยันว่ารับแล้ว จึงเผื่อเวลาให้ส่งออกหมดก่อนปิด
        try await Task.sleep(for: .milliseconds(300))
    }

    /// ข้อความล่าสุดที่เครื่องอื่นก๊อปไว้
    func receive() async throws -> String {
        try open()
        defer { close() }
        guard let node else { throw LomaFailure.unreachable }
        guard !node.peers().isEmpty else { throw LomaFailure.notPaired }
        try await waitUntil { self.received != nil || self.peers.contains(where: \.connected) }
        do {
            try await waitUntil(seconds: 1) { self.received != nil }
        } catch LomaFailure.unreachable {
            throw LomaFailure.nothing // ต่อได้ แต่อีกฝั่งยังไม่ได้ก๊อปอะไร
        }
        return received ?? ""
    }

    private func waitUntil(seconds: Double = 6, _ done: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(seconds)
        while !done() {
            guard ContinuousClock.now < deadline else { throw LomaFailure.unreachable }
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    fileprivate func refresh() { peers = node?.peers() ?? [] }

    fileprivate func arrived(_ text: String) { received = text }
}

/// Rust เรียกจากเธรดของตัวเอง
private final class Listener: LomaListener, @unchecked Sendable {
    private weak var owner: Loma?
    private let store: Store

    init(owner: Loma, store: Store) {
        self.owner = owner
        self.store = store
    }

    func onClipboard(text: String) { Task { @MainActor [weak owner] in owner?.arrived(text) } }
    func onPodChanged(pod: Data) { store.save(pod: pod) }
    func onPeersChanged() { Task { @MainActor [weak owner] in owner?.refresh() } }
}

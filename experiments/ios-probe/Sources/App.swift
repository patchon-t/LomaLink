import SwiftUI

@main
struct LomaProbeApp: App {
    @Environment(\.scenePhase) private var phase
    @State private var opened = false

    var body: some Scene {
        WindowGroup { Home(loma: .shared) }
            .onChange(of: phase, initial: true) { _, now in
                // เทสต์รันอยู่ในแอปนี้ ถ้าหน้าจอเชื่อมต่อค้างไว้จะวัดคำสั่งลัดจากสภาพปิดไม่ได้
                guard ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil else { return }
                if now == .active, !opened {
                    opened = (try? Loma.shared.open()) != nil
                } else if now == .background, opened {
                    opened = false
                    Loma.shared.close()
                }
            }
    }
}

struct Home: View {
    @ObservedObject var loma: Loma
    @State private var scanning = false
    @State private var busy = false
    @State private var message: String?

    var body: some View {
        NavigationStack {
            List {
                Section("เครื่องของคุณ") {
                    if loma.peers.isEmpty { Text("ยังไม่มี พิมพ์ loma pair บน Ubuntu แล้วสแกน QR") }
                    ForEach(loma.peers, id: \.id) { peer in
                        LabeledContent(peer.name, value: peer.connected ? "เชื่อมอยู่" : "กำลังหา")
                            .swipeActions { Button("ถอดออก", role: .destructive) { loma.remove(peer) } }
                    }
                    Button(busy ? "กำลังจับคู่" : "สแกน QR เพื่อจับคู่") { scanning = true }.disabled(busy)
                }
                Section("ส่ง") {
                    // ปุ่มวางของระบบอ่านคลิปบอร์ดได้โดยไม่ขึ้นถามสิทธิ์
                    PasteButton(payloadType: String.self) { texts in
                        guard let text = texts.first else { return }
                        Task { @MainActor in await run("ส่งแล้ว") { try await loma.send(text) } }
                    }
                }
                Section("รับ") {
                    if let text = loma.received {
                        Text(text).lineLimit(4)
                        Button("คัดลอก") { UIPasteboard.general.string = text }
                    } else {
                        Text("ยังไม่มีข้อความจากเครื่องอื่น")
                    }
                }
            }
            .navigationTitle("Loma ทดลอง")
        }
        .sheet(isPresented: $scanning) {
            Scanner { code in
                scanning = false
                busy = true
                Task { @MainActor in
                    await run("จับคู่แล้ว") { _ = try await loma.join(code) }
                    busy = false
                }
            }
            .ignoresSafeArea()
        }
        .alert(message ?? "", isPresented: Binding(get: { message != nil }, set: { if !$0 { message = nil } })) {}
    }

    @MainActor private func run(_ done: String, _ work: () async throws -> Void) async {
        do {
            try await work()
            message = done
        } catch let failure as LomaFailure {
            message = String(localized: failure.localizedStringResource)
        } catch {
            message = "ไม่สำเร็จ (\(error))"
        }
    }
}

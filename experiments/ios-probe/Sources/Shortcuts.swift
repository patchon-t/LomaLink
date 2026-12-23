import AppIntents

/// ใช้คู่กับ "รับคลิปบอร์ด" (Get Clipboard) ของแอปคำสั่งลัด แล้วผูกกับการแตะหลังเครื่องหรือปุ่ม Action
struct SendIntent: AppIntent {
    static let title: LocalizedStringResource = "ส่งไปเครื่องของฉัน"
    static let description = IntentDescription("ส่งข้อความไปยังคลิปบอร์ดของเครื่องที่จับคู่ไว้")

    @Parameter(title: "ข้อความ") var text: String

    static var parameterSummary: some ParameterSummary { Summary("ส่ง \(\.$text) ไปเครื่องของฉัน") }

    init() {}
    init(text: String) { self.text = text }

    @MainActor func perform() async throws -> some IntentResult {
        try await Loma.shared.send(text)
        return .result()
    }
}

/// ต่อด้วย "คัดลอกไปยังคลิปบอร์ด" (Copy to Clipboard) ของแอปคำสั่งลัด
struct ReceiveIntent: AppIntent {
    static let title: LocalizedStringResource = "ดึงข้อความล่าสุดจากเครื่องของฉัน"
    static let description = IntentDescription("คืนข้อความที่ก๊อปล่าสุดบนเครื่องที่จับคู่ไว้")

    @MainActor func perform() async throws -> some IntentResult & ReturnsValue<String> {
        .result(value: try await Loma.shared.receive())
    }
}

import Foundation
import Security

/// กุญแจประจำเครื่องอยู่ใน Keychain ไม่ถูกสำรองไปเครื่องอื่น ห้ามเก็บเนื้อหาคลิปบอร์ด
struct Store {
    var name = "main"

    struct KeychainError: Error { let status: OSStatus }

    private var item: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "dev.loma.identity",
         kSecAttrAccount as String: name]
    }

    func identity() throws -> Data {
        var query = item
        query[kSecReturnData as String] = true
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecSuccess, let data = found as? Data { return data }
        // สร้างใหม่เฉพาะเมื่อไม่มีจริง ๆ ถ้าอ่านไม่ได้เพราะเหตุอื่นต้องไม่ทับของเดิม
        guard status == errSecItemNotFound else { throw KeychainError(status: status) }
        let fresh = try generateIdentity()
        var new = item
        new[kSecValueData as String] = fresh
        // คำสั่งลัดต้องใช้ได้ขณะล็อกหน้าจอ หลังปลดล็อกครั้งแรกแล้ว
        new[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let added = SecItemAdd(new as CFDictionary, nil)
        guard added == errSecSuccess else { throw KeychainError(status: added) }
        return fresh
    }

    private var podKey: String { "pod-\(name)" }

    var pod: Data { UserDefaults.standard.data(forKey: podKey) ?? Data() }

    func save(pod: Data) { UserDefaults.standard.set(pod, forKey: podKey) }

    func erase() {
        SecItemDelete(item as CFDictionary)
        UserDefaults.standard.removeObject(forKey: podKey)
    }
}

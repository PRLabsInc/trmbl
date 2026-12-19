import CryptoKit
import Foundation

private let purpose = Data("si.prlabs.trmbl history".utf8)

private func put(_ data: Data, _ out: UnsafeMutablePointer<UInt8>, _ room: Int) -> Int32 {
    guard data.count <= room else { return -1 }
    data.copyBytes(to: out, count: data.count)
    return Int32(data.count)
}

private func lock(_ secret: SharedSecret) -> SymmetricKey {
    secret.hkdfDerivedSymmetricKey(using: SHA256.self, salt: Data(), sharedInfo: purpose, outputByteCount: 32)
}

@_cdecl("oh_vault_ready")
public func vaultReady() -> Int32 {
    SecureEnclave.isAvailable ? 1 : 0
}

@_cdecl("oh_vault_wrap")
public func vaultWrap(_ bytes: UnsafePointer<UInt8>, _ count: Int, _ out: UnsafeMutablePointer<UInt8>, _ room: Int) -> Int32 {
    do {
        let chip = try SecureEnclave.P256.KeyAgreement.PrivateKey()
        let once = P256.KeyAgreement.PrivateKey()
        let key = lock(try once.sharedSecretFromKeyAgreement(with: chip.publicKey))
        guard let box = try AES.GCM.seal(Data(bytes: bytes, count: count), using: key).combined else { return -1 }
        var whole = Data([1])
        let held = chip.dataRepresentation
        whole.append(UInt8(held.count >> 8))
        whole.append(UInt8(held.count & 255))
        whole.append(held)
        whole.append(once.publicKey.x963Representation)
        whole.append(box)
        return put(whole, out, room)
    } catch {
        return -1
    }
}

@_cdecl("oh_vault_unwrap")
public func vaultUnwrap(_ bytes: UnsafePointer<UInt8>, _ count: Int, _ out: UnsafeMutablePointer<UInt8>, _ room: Int) -> Int32 {
    let whole = [UInt8](UnsafeBufferPointer(start: bytes, count: count))
    guard whole.count > 3, whole[0] == 1 else { return -1 }
    let size = Int(whole[1]) << 8 | Int(whole[2])
    guard whole.count > 3 + size + 65 else { return -1 }
    do {
        let chip = try SecureEnclave.P256.KeyAgreement.PrivateKey(dataRepresentation: Data(whole[3..<3 + size]))
        let once = try P256.KeyAgreement.PublicKey(x963Representation: Data(whole[3 + size..<3 + size + 65]))
        let key = lock(try chip.sharedSecretFromKeyAgreement(with: once))
        return put(try AES.GCM.open(AES.GCM.SealedBox(combined: Data(whole[(3 + size + 65)...])), using: key), out, room)
    } catch {
        return -1
    }
}

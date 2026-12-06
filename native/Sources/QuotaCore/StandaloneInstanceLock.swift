import CQuotaBarFFI
import Foundation

public final class StandaloneInstanceLock: @unchecked Sendable {
    private let handle: OpaquePointer

    public init(url: URL) throws {
        var errorPtr: UnsafeMutablePointer<CChar>?
        let raw = url.path.withCString { cPath in
            quotabar_ffi_instance_lock_acquire(cPath, &errorPtr)
        }
        if let errorPtr {
            quotabar_ffi_string_free(errorPtr)
        }
        guard let raw else {
            throw POSIXError(.EWOULDBLOCK)
        }
        handle = raw
    }

    deinit {
        quotabar_ffi_instance_lock_free(handle)
    }
}

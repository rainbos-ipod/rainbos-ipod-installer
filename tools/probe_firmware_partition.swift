// Read-only probe of an iPod's firmware partition.
//
// Privilege: opens the raw device through Apple's /usr/libexec/authopen with O_RDONLY and receives
// the descriptor over a socketpair (SCM_RIGHTS). Nothing is chmod'd, nothing runs as root, and this
// program contains no write path to the device. macOS prompts (Touch ID) once per open.
//
//   swift probe_firmware_partition.swift /dev/rdiskN [--dump DIR]
//
// Layout facts (partition header, 40-byte !ATA directory entries, image base candidates, byte-sum
// checksum) are documented by the ipod-classic-firmware-research and iPod5.5Firm projects and are
// re-derived against the device here rather than assumed.

import CryptoKit
import Darwin
import Foundation

let argv = CommandLine.arguments
guard argv.count >= 2 else {
    FileHandle.standardError.write("usage: \(argv[0]) /dev/rdiskN [--dump DIR]\n".data(using: .utf8)!)
    exit(2)
}
let path = argv[1]
let dumpDir: String? = argv.contains("--dump") ? argv[argv.firstIndex(of: "--dump")! + 1] : nil

// MARK: - read-only descriptor through authopen

// One recvmsg on the socketpair: returns a descriptor if authopen passed one, else nil.
func receiveDescriptor(sock: Int32, buffer: UnsafeMutableRawPointer, count: Int) -> Int32? {
    let controlSize = MemoryLayout<cmsghdr>.stride + MemoryLayout<Int32>.stride * 8
    let control = UnsafeMutableRawPointer.allocate(byteCount: controlSize, alignment: 8)
    defer { control.deallocate() }
    var iov = iovec(iov_base: buffer, iov_len: count)
    var msg = msghdr()
    msg.msg_name = nil
    msg.msg_namelen = 0
    msg.msg_iovlen = 1
    msg.msg_control = control
    msg.msg_controllen = UInt32(controlSize)
    msg.msg_flags = 0
    var descriptor: Int32? = nil
    // CMSG_FIRSTHDR/CMSG_DATA/CMSG_NXTHDR are C macros and are not imported into Swift, so the
    // control-message walk is done by hand with the BSD alignment rules.
    func align(_ n: Int) -> Int { (n + 3) & ~3 }
    let entrySize = MemoryLayout<cmsghdr>.size
    let dataOffset = align(entrySize)
    withUnsafeMutablePointer(to: &iov) { iovPointer in
        msg.msg_iov = iovPointer
        withUnsafeMutablePointer(to: &msg) { header in
            guard recvmsg(sock, header, 0) > 0 else { return }
            let total = Int(header.pointee.msg_controllen)
            guard total >= entrySize, let base = header.pointee.msg_control else { return }
            var consumed = 0
            while consumed + entrySize <= total {
                let item = (base + consumed).assumingMemoryBound(to: cmsghdr.self)
                let length = Int(item.pointee.cmsg_len)
                if length < entrySize || consumed + length > total { break }
                if item.pointee.cmsg_level == SOL_SOCKET && item.pointee.cmsg_type == SCM_RIGHTS {
                    var passed: Int32 = 0
                    memcpy(&passed, base + consumed + dataOffset, MemoryLayout<Int32>.size)
                    descriptor = passed
                    break
                }
                let advanced = align(length)
                if advanced == 0 { break }
                consumed += advanced
            }
        }
    }
    return descriptor
}

func openReadOnly(_ path: String) -> Int32 {
    var pair = [Int32](repeating: 0, count: 2)
    let madePair = pair.withUnsafeMutableBufferPointer { socketpair(AF_UNIX, SOCK_STREAM, 0, $0.baseAddress!) }
    guard madePair == 0 else { die("socketpair: \(String(cString: strerror(errno)))") }
    let proc = Process()
    proc.executableURL = URL(fileURLWithPath: "/usr/libexec/authopen")
    proc.arguments = ["-stdoutpipe", "-o", String(O_RDONLY), path] // O_RDONLY == 0
    proc.standardInput = FileHandle.nullDevice
    proc.standardOutput = FileHandle(fileDescriptor: pair[1], closeOnDealloc: false)
    do { try proc.run() } catch { die("cannot run authopen: \(error)") }
    close(pair[1])
    print("(waiting for the macOS authorization prompt)")

    var buffer = [UInt8](repeating: 0, count: 4096)
    var received: Int32? = nil
    while true {
        received = buffer.withUnsafeMutableBytes { receiveDescriptor(sock: pair[0], buffer: $0.baseAddress!, count: $0.count) }
        if received != nil || !proc.isRunning { break }
        usleep(200_000)
    }
    proc.waitUntilExit()
    close(pair[0])
    if let descriptor = received { return descriptor }
    die("authopen gave no descriptor (status \(proc.terminationStatus)) — authorization declined or unavailable")
}

func die(_ message: String) -> Never {
    FileHandle.standardError.write("error: \(message)\n".data(using: .utf8)!)
    exit(1)
}

let fd = openReadOnly(path)
defer { close(fd) }

/// A raw device short-reads, so keep reading until the request is satisfied or the device stops.
func read(_ offset: off_t, _ count: Int) -> [UInt8]? {
    var data = [UInt8](repeating: 0, count: count)
    var done = 0
    while done < count {
        let n = data.withUnsafeMutableBytes { pread(fd, $0.baseAddress!.advanced(by: done), count - done, offset + off_t(done)) }
        if n <= 0 { break }
        done += n
    }
    return done > 0 ? Array(data[0..<done]) : nil
}

func le32(_ d: [UInt8], _ o: Int) -> UInt32 {
    guard o + 4 <= d.count else { return 0 }
    return UInt32(d[o]) | UInt32(d[o + 1]) << 8 | UInt32(d[o + 2]) << 16 | UInt32(d[o + 3]) << 24
}
func le16(_ d: [UInt8], _ o: Int) -> UInt16 { UInt16(d[o]) | UInt16(d[o + 1]) << 8 }
func ascii(_ d: [UInt8], _ o: Int, _ n: Int) -> String {
    guard o + n <= d.count else { return "" }
    return String(bytes: d[o..<o + n], encoding: .ascii) ?? ""
}
func byteSum(_ d: [UInt8]) -> UInt32 {
    var sum: UInt32 = 0
    for b in d { sum = sum &+ UInt32(b) }
    return sum
}
func hex(_ d: [UInt8], _ limit: Int = 32) -> String {
    d.prefix(limit).map { String(format: "%02x", $0) }.joined(separator: " ")
}

// MARK: - MBR

guard let mbr = read(0, 512), mbr.count == 512, mbr[510] == 0x55, mbr[511] == 0xAA else {
    die("no MBR signature at LBA 0")
}
print("== MBR (\(path)) ==")
var firmwareStart: off_t? = nil
var firmwareSectors: UInt32 = 0
var fatStart: off_t? = nil
for slot in 0..<4 {
    let e = 0x1BE + slot * 16
    let type = mbr[e + 4]
    let start = le32(mbr, e + 8)
    let count = le32(mbr, e + 12)
    let label = type == 0 ? "type 0 (firmware candidate)"
        : (type == 0x0B || type == 0x0C) ? "FAT32" : String(format: "type 0x%02X", type)
    print(String(format: "  entry %d: %@  start LBA %u  sectors %u (%.2f GiB)", slot, label, start, count, Double(count) / 2_097_152))
    if type == 0 && count > 0 && firmwareStart == nil { firmwareStart = off_t(start) * 512; firmwareSectors = count }
    if (type == 0x0B || type == 0x0C) && fatStart == nil { fatStart = off_t(start) * 512 }
}
guard let fwStart = firmwareStart else { die("no firmware partition (MBR entry with type 0) found") }
let fwSize = off_t(firmwareSectors) * 512
print(String(format: "  FAT32 volume starts at 0x%llx; firmware partition at 0x%llx (%lld bytes, %.1f MiB)",
             fatStart ?? 0, fwStart, fwSize, Double(fwSize) / 1_048_576))

// MARK: - partition header

let head = read(fwStart, 0x10000) ?? []
let banner = ascii(head, 0, 16)
let magic = ascii(head, 0x100, 4)
let dirField = le32(head, 0x104)
let formatVersion = le16(head, 0x10A)
print("\n== firmware partition header ==")
print("  banner @0x000: \"\(banner)\"  magic @0x100: \"\(magic)\"  dir field @0x104: 0x\(String(dirField, radix: 16))  format @0x10A: \(formatVersion)")
if magic != "]ih[" { die("expected the ]ih[ magic, found \"\(magic)\"") }

// One sector past the dir field, per the documented format; confirm by finding a valid entry.
var blockSize = 0
var dirOffset = 0
for candidate in [512, 4096, 1024, 2048] {
    let at = Int(dirField) + candidate
    let dev = ascii(head, at, 4)
    if dev == "!ATA" || dev == "DNAN" { blockSize = candidate; dirOffset = at; break }
}
if dirOffset == 0 { die("no !ATA entry at dir field + sector for any candidate block size") }
print("  block size: \(blockSize), image directory at partition offset 0x\(String(dirOffset, radix: 16))")

// MARK: - image directory

struct Image {
    var name: String
    var dev: String
    var id: UInt32
    var devOffset: UInt32
    var len: UInt32
    var addr: UInt32
    var entryOffset: UInt32
    var chksum: UInt32
    var vers: UInt32
    var loadAddr: UInt32
    var index: Int
}
var images: [Image] = []
for slot in 0..<10 {
    let e = dirOffset + slot * 40
    let dev = ascii(head, e, 4)
    guard dev == "!ATA" || dev == "DNAN" else { continue }
    let raw = ascii(head, e + 4, 4)
    images.append(Image(name: String(raw.reversed()), dev: dev, id: le32(head, e + 8), devOffset: le32(head, e + 12),
                        len: le32(head, e + 16), addr: le32(head, e + 20), entryOffset: le32(head, e + 24),
                        chksum: le32(head, e + 28), vers: le32(head, e + 32), loadAddr: le32(head, e + 36), index: slot))
}
print("\n== image directory (\(images.count) entries) ==")
for i in images {
    print(String(format: "  [%d] %@   id=%u dev=%@ devOffset=0x%llx len=0x%llx (%.2f MiB) addr=0x%08x entry=0x%llx chksum=0x%08x vers=0x%04x load=0x%08x",
                 i.index, i.name.padding(toLength: 5, withPad: " ", startingAt: 0), i.id, i.dev, i.devOffset, i.len, Double(i.len) / 1_048_576, i.addr, i.entryOffset, i.chksum, i.vers, i.loadAddr))
}
if !images.contains(where: { $0.name == "osos" }) { die("no osos entry") }
if images.contains(where: { $0.entryOffset != 0 }) { print("  NOTE: an entry has a non-zero entry point: an added boot loader (Rockbox) is present.") }

// MARK: - image base, confirmed by the osos byte sum

func load(_ image: Image, _ base: Int) -> [UInt8] {
    read(fwStart + off_t(base) + off_t(image.devOffset), Int(image.len)) ?? []
}
var imageBase = -1
if let osos = images.first(where: { $0.name == "osos" }) {
    print("\n== which image base, and is this image still stock? ==")
    var found = -1
    for base in [2048, 512, 1024, 4096, 0] {
        let data = load(osos, base)
        guard !data.isEmpty else { continue }
        let whole = byteSum(data)
        let applePart = Array(data[0..<min(Int(osos.entryOffset), data.count)])
        let apple = byteSum(applePart)
        print(String(format: "  base 0x%x: sum(len) 0x%08x  sum(entry 0x%x) 0x%08x  dir 0x%08x -> %@",
                     base, whole, osos.entryOffset, apple, osos.chksum,
                     whole == osos.chksum ? "len MATCHES" : (apple == osos.chksum ? "APPLE PART MATCHES" : "no")))
        if (whole == osos.chksum || apple == osos.chksum) && found < 0 { found = base }
    }
    if found < 0 { print("  no candidate base reproduces the stored checksum: the image has been rewritten in place.") }
    else { imageBase = found; print("  image base: 0x\(String(found, radix: 16))") }
}
if imageBase < 0 {
    print("  continuing with image base 0 (the first block past the directory tail).")
    imageBase = 0
}

// MARK: - verify, dump, and map the layout

try? FileManager.default.createDirectory(atPath: dumpDir ?? ".", withIntermediateDirectories: true)
print("\n== images ==")
var placed: [(name: String, start: UInt32, len: UInt32)] = []
for i in images {
    let data = load(i, imageBase)
    let sum = byteSum(data)
    let digest = SHA256.hash(data: Data(data)).map { String(format: "%02x", $0) }.joined()
    let verified = (i.name == "aupd") ? "not checked (encrypted)" : (sum == i.chksum ? "checksum ok" : "CHECKSUM MISMATCH, actual 0x\(String(sum, radix: 16))")
    let label = i.name.padding(toLength: 5, withPad: " ", startingAt: 0)
    let at = off_t(imageBase) + off_t(i.devOffset)
    print(String(format: "  %@ len 0x%llx  partition offset 0x%llx  %@  sha256 %@", label, UInt64(i.len), UInt64(at), verified as NSString, digest as NSString))
    placed.append((i.name, i.devOffset, i.len))
    if let dir = dumpDir, !data.isEmpty {
        let out = "\(dir)/\(i.name).bin"
        try? Data(data).write(to: URL(fileURLWithPath: out))
        print("      dumped \(data.count) bytes to \(out)")
    }
    if i.name == "osos", i.entryOffset != 0, i.len > i.entryOffset {
        let tail = Array(data[min(Int(i.entryOffset), data.count)...])
        var words: [String] = []
        var current = ""
        for b in tail {
            if b >= 32 && b < 127 { current.append(Character(UnicodeScalar(b))) }
            else { if current.count >= 5 { words.append(current) }; current = "" }
        }
        print("      \(tail.count) bytes past Apple code at 0x\(String(i.entryOffset, radix: 16)); strings there:")
        for word in Set(words).sorted().prefix(20) { print("        \(word)") }
    }
}
if let dir = dumpDir {
    let headerRegion = read(fwStart, imageBase + dirOffset + 0x400) ?? []
    try? Data(headerRegion).write(to: URL(fileURLWithPath: "\(dir)/partition_header.bin"))
    print("      dumped header + image directory to \(dir)/partition_header.bin")
    var whole = Data()
    var at = 0
    while at < Int(fwSize) {
        let chunk = read(fwStart + off_t(at), min(1 << 20, Int(fwSize) - at)) ?? []
        if chunk.isEmpty { break }
        whole.append(Data(chunk))
        at += chunk.count
    }
    try? whole.write(to: URL(fileURLWithPath: "\(dir)/firmware_partition.bin"))
    print("      dumped the whole firmware partition (\(whole.count) of \(fwSize) bytes) to \(dir)/firmware_partition.bin")
}

print("\n== free space inside the partition ==")
placed.sort { $0.start < $1.start }
var cursor = UInt32(imageBase) + UInt32(dirOffset)
for p in placed {
    if p.start > cursor { print(String(format: "  gap 0x%llx..0x%llx  (%d bytes free)", cursor, p.start, p.start - cursor)) }
    cursor = max(cursor, p.start + p.len)
}
print(String(format: "  used ends at 0x%llx; partition is %lld bytes -> tail free 0x%llx bytes (%.1f MiB)",
             cursor, fwSize, UInt64(fwSize) - UInt64(cursor), Double(UInt64(fwSize) - UInt64(cursor)) / 1_048_576))

// What the earliest end-of-image check in the reset code allows is a later ticket; here just the shape.
if let osos = images.first(where: { $0.name == "osos" }) {
    let first = read(fwStart + off_t(imageBase) + off_t(osos.devOffset), 0x400) ?? []
    print("\n== osos first bytes ==")
    print("  0x000: \(hex(first, 16))")
    print("  0x020: \(ascii(first, 0x20, 16))")
    print("  words 0x300-0x318: " + stride(from: 0x300, to: 0x31c, by: 4).map { String(format: "%08x", le32(first, $0)) }.joined(separator: " "))
}

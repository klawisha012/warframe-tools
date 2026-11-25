"""Read-only process memory access for Warframe (no debugger, no writes).

Handle rights: PROCESS_QUERY_INFORMATION | PROCESS_VM_READ only.
"""
import ctypes
import ctypes.wintypes as wt
import struct
import sys

k32 = ctypes.WinDLL("kernel32", use_last_error=True)

PROCESS_QUERY_INFORMATION = 0x0400
PROCESS_VM_READ = 0x0010
TH32CS_SNAPMODULE = 0x00000008
TH32CS_SNAPMODULE32 = 0x00000010
MEM_COMMIT = 0x1000
MEM_PRIVATE = 0x20000
PAGE_GUARD = 0x100
PAGE_NOACCESS = 0x01
WRITABLE = {0x04, 0x08, 0x40, 0x80}  # RW, WRITECOPY, EXECUTE_READWRITE, EXECUTE_WRITECOPY


class MODULEENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wt.DWORD),
        ("th32ModuleID", wt.DWORD),
        ("th32ProcessID", wt.DWORD),
        ("GlblcntUsage", wt.DWORD),
        ("ProccntUsage", wt.DWORD),
        ("modBaseAddr", ctypes.c_void_p),
        ("modBaseSize", wt.DWORD),
        ("hModule", wt.HMODULE),
        ("szModule", wt.WCHAR * 256),
        ("szExePath", wt.WCHAR * 260),
    ]


class MEMORY_BASIC_INFORMATION64(ctypes.Structure):
    _fields_ = [
        ("BaseAddress", ctypes.c_ulonglong),
        ("AllocationBase", ctypes.c_ulonglong),
        ("AllocationProtect", wt.DWORD),
        ("__alignment1", wt.DWORD),
        ("RegionSize", ctypes.c_ulonglong),
        ("State", wt.DWORD),
        ("Protect", wt.DWORD),
        ("Type", wt.DWORD),
        ("__alignment2", wt.DWORD),
    ]


class Process:
    def __init__(self, pid):
        self.pid = pid
        self.h = k32.OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid
        )
        if not self.h:
            raise OSError(ctypes.get_last_error(), "OpenProcess failed")

    def close(self):
        if self.h:
            k32.CloseHandle(self.h)
            self.h = None

    def module_base(self, name="Warframe.x64.exe"):
        snap = k32.CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid)
        if snap == ctypes.c_void_p(-1).value:
            raise OSError(ctypes.get_last_error(), "snapshot failed")
        try:
            me = MODULEENTRY32W()
            me.dwSize = ctypes.sizeof(me)
            ok = k32.Module32FirstW(snap, ctypes.byref(me))
            while ok:
                if me.szModule.lower() == name.lower():
                    return int(me.modBaseAddr), int(me.modBaseSize)
                ok = k32.Module32NextW(snap, ctypes.byref(me))
        finally:
            k32.CloseHandle(snap)
        raise LookupError("module not found")

    def regions(self, private_only=True, writable_only=True, min_size=0x1000):
        mbi = MEMORY_BASIC_INFORMATION64()
        addr = 0
        max_addr = 0x7FFFFFFFFFFF
        while addr < max_addr:
            got = k32.VirtualQueryEx(
                self.h, ctypes.c_void_p(addr), ctypes.byref(mbi), ctypes.sizeof(mbi)
            )
            if not got:
                break
            base = int(mbi.BaseAddress)
            size = int(mbi.RegionSize)
            if size == 0:
                break
            if (
                int(mbi.State) == MEM_COMMIT
                and size >= min_size
                and not (int(mbi.Protect) & PAGE_GUARD)
                and int(mbi.Protect) != PAGE_NOACCESS
                and (not private_only or int(mbi.Type) == MEM_PRIVATE)
                and (not writable_only or int(mbi.Protect) in WRITABLE)
            ):
                yield base, size, int(mbi.Protect)
            addr = base + size

    def read(self, addr, size):
        buf = ctypes.create_string_buffer(size)
        n = ctypes.c_size_t(0)
        ok = k32.ReadProcessMemory(
            self.h, ctypes.c_void_p(addr), buf, size, ctypes.byref(n)
        )
        if not ok:
            return None
        return buf.raw[: n.value]

    def read_u64(self, addr):
        b = self.read(addr, 8)
        return struct.unpack("<Q", b)[0] if b else None

    def scan_qword(self, value, chunk=4 << 20, progress=False):
        pat = struct.pack("<Q", value)
        hits = []
        for base, size, _prot in self.regions():
            off = 0
            while off < size:
                want = min(chunk, size - off)
                data = self.read(base + off, want)
                if data:
                    start = 0
                    while True:
                        i = data.find(pat, start)
                        if i < 0:
                            break
                        addr = base + off + i
                        if addr % 8 == 0:
                            hits.append(addr)
                        start = i + 1
                off += want
            if progress:
                print(f"  region {base:#x}+{size:#x} hits={len(hits)}", file=sys.stderr)
        return hits


def main():
    pid = int(sys.argv[1])
    p = Process(pid)
    try:
        base, size = p.module_base()
        print(f"base={base:#x} size={size:#x}")
        pat = struct.pack("<Q", base + 0x22F5230)
        n = 0
        for b, s, prot in p.regions():
            n += 1
        print(f"private writable regions: {n}")
    finally:
        p.close()


if __name__ == "__main__":
    main()

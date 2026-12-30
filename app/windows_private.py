"""Restrict Windows permissions on application-managed music data."""

import ctypes
import os
import re
import shutil
import stat
import tempfile
import threading
from ctypes import wintypes
from pathlib import Path


_lock = threading.Lock()
_migrated: set[Path] = set()


class _FileInformation(ctypes.Structure):
    _fields_ = [
        ("attributes", wintypes.DWORD), ("creation", wintypes.FILETIME),
        ("access", wintypes.FILETIME), ("write", wintypes.FILETIME),
        ("volume", wintypes.DWORD), ("size_high", wintypes.DWORD),
        ("size_low", wintypes.DWORD), ("links", wintypes.DWORD),
        ("index_high", wintypes.DWORD), ("index_low", wintypes.DWORD),
    ]


class _WindowsPermissions:
    def __init__(self):
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.security = ctypes.WinDLL("advapi32", use_last_error=True)
        ptr = ctypes.c_void_p
        out = ctypes.POINTER(ptr)
        self._bind(self.kernel, "CreateFileW", wintypes.HANDLE, wintypes.LPCWSTR,
                   wintypes.DWORD, wintypes.DWORD, ptr, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
        self._bind(self.kernel, "CloseHandle", wintypes.BOOL, wintypes.HANDLE)
        self._bind(self.kernel, "LocalFree", ptr, ptr)
        self._bind(self.kernel, "GetCurrentProcess", wintypes.HANDLE)
        self._bind(self.kernel, "GetFileInformationByHandle", wintypes.BOOL,
                   wintypes.HANDLE, ctypes.POINTER(_FileInformation))
        self._bind(self.security, "OpenProcessToken", wintypes.BOOL, wintypes.HANDLE, wintypes.DWORD, out)
        self._bind(self.security, "GetTokenInformation", wintypes.BOOL, ptr, ctypes.c_int, ptr,
                   wintypes.DWORD, ctypes.POINTER(wintypes.DWORD))
        self._bind(self.security, "ConvertSidToStringSidW", wintypes.BOOL, ptr, out)
        self._bind(self.security, "ConvertStringSecurityDescriptorToSecurityDescriptorW", wintypes.BOOL,
                   wintypes.LPCWSTR, wintypes.DWORD, out, out)
        self._bind(self.security, "GetSecurityInfo", wintypes.DWORD, wintypes.HANDLE, ctypes.c_int,
                   wintypes.DWORD, out, out, out, out, out)
        self._bind(self.security, "GetSecurityDescriptorControl", wintypes.BOOL, ptr,
                   ctypes.POINTER(wintypes.WORD), ctypes.POINTER(wintypes.DWORD))
        self._bind(self.security, "GetAce", wintypes.BOOL, ptr, wintypes.DWORD, out)
        self._bind(self.security, "SetKernelObjectSecurity", wintypes.BOOL, wintypes.HANDLE, wintypes.DWORD, ptr)
        self.user = self._current_user()
        self.trusted = {self.user, "S-1-5-18", "S-1-5-32-544"}

    @staticmethod
    def _bind(library, name, result, *args):
        function = getattr(library, name)
        function.restype = result
        function.argtypes = args

    @staticmethod
    def _check(result):
        if not result:
            raise ctypes.WinError(ctypes.get_last_error())

    def _sid_text(self, sid):
        text = ctypes.c_void_p()
        self._check(self.security.ConvertSidToStringSidW(sid, ctypes.byref(text)))
        try:
            return ctypes.wstring_at(text)
        finally:
            self.kernel.LocalFree(text)

    def _current_user(self):
        token = ctypes.c_void_p()
        self._check(self.security.OpenProcessToken(self.kernel.GetCurrentProcess(), 8, ctypes.byref(token)))
        try:
            size = wintypes.DWORD()
            self.security.GetTokenInformation(token, 1, None, 0, ctypes.byref(size))
            if not 0 < size.value <= 65536:
                raise OSError("無法取得 Windows 使用者識別碼")
            buffer = ctypes.create_string_buffer(size.value)
            self._check(self.security.GetTokenInformation(token, 1, buffer, size, ctypes.byref(size)))
            return self._sid_text(ctypes.cast(buffer, ctypes.POINTER(ctypes.c_void_p))[0])
        finally:
            self.kernel.CloseHandle(token)

    def secure(self, path: Path, directory: bool):
        # Open the object itself and hold it without delete sharing while changing its ACL.
        handle = self.kernel.CreateFileW(str(path), 0x20000 | 0x40000 | 0x80, 3, None, 3,
                                         0x02000000 | 0x00200000, None)
        if handle == ctypes.c_void_p(-1).value:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            info = _FileInformation()
            self._check(self.kernel.GetFileInformationByHandle(handle, ctypes.byref(info)))
            if info.attributes & 0x400 or bool(info.attributes & 0x10) != directory or (not directory and info.links != 1):
                raise OSError(f"拒絕調整連結或非一般檔案的權限：{path}")
            owner, acl, descriptor = (ctypes.c_void_p() for _ in range(3))
            status = self.security.GetSecurityInfo(handle, 1, 1 | 4, ctypes.byref(owner), None,
                                                   ctypes.byref(acl), None, ctypes.byref(descriptor))
            if status:
                raise ctypes.WinError(status)
            try:
                if not owner.value or self._sid_text(owner) != self.user or not acl.value:
                    raise OSError(f"資料不屬於目前使用者或缺少權限清單：{path}")
                control, revision = wintypes.WORD(), wintypes.DWORD()
                self._check(self.security.GetSecurityDescriptorControl(descriptor, ctypes.byref(control), ctypes.byref(revision)))
                # ACL header contains AceCount at byte 4. Only inherited grants may be replaced.
                count = ctypes.c_ushort.from_address(acl.value + 4).value
                private = bool(control.value & 0x1000)
                for index in range(count):
                    ace = ctypes.c_void_p()
                    self._check(self.security.GetAce(acl, index, ctypes.byref(ace)))
                    header = (ctypes.c_ubyte * 4).from_address(ace.value)
                    if header[0] != 0:
                        raise OSError(f"資料含有需手動確認的權限規則：{path}")
                    sid = self._sid_text(ctypes.c_void_p(ace.value + 8))
                    if sid not in self.trusted:
                        if not header[1] & 0x10:
                            raise OSError(f"資料含有需手動確認的明確授權：{path}")
                        private = False
                if private:
                    return
            finally:
                self.kernel.LocalFree(descriptor)
            inheritance = "OICI" if directory else ""
            sddl = f"D:P(A;{inheritance};FA;;;SY)(A;{inheritance};FA;;;BA)(A;{inheritance};FA;;;{self.user})"
            restricted = ctypes.c_void_p()
            self._check(self.security.ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl, 1, ctypes.byref(restricted), None))
            try:
                # This changes this object only. Children are checked individually.
                self._check(self.security.SetKernelObjectSecurity(handle, 4 | 0x80000000, restricted))
            finally:
                self.kernel.LocalFree(restricted)
        finally:
            self.kernel.CloseHandle(handle)


_permissions = None


def _split_legacy_failed_logs(root: Path, permissions: _WindowsPermissions) -> None:
    """Replace only Rustunes' known two-name failed-log links with private copies."""
    logs = root / "logs"
    failed = logs / "failed"
    for directory in (logs, failed):
        if not directory.exists():
            return
        metadata = directory.lstat()
        if (not stat.S_ISDIR(metadata.st_mode)
                or getattr(metadata, "st_file_attributes", 0) & 0x400
                or directory.resolve() != directory):
            raise OSError(f"拒絕經由連結調整日誌權限：{directory}")
    for alias in failed.iterdir():
        if not re.fullmatch(r"[0-9]+-[0-9]+\.log", alias.name):
            continue
        metadata = alias.lstat()
        if metadata.st_nlink != 2:
            continue
        original = logs / alias.name
        if (not stat.S_ISREG(metadata.st_mode)
                or getattr(metadata, "st_file_attributes", 0) & 0x400
                or not original.exists()
                or not os.path.samestat(metadata, original.lstat())):
            continue
        # Do not change the shared file's ACL. Secure a new file before copying.
        fd, name = tempfile.mkstemp(prefix=".log-copy-", dir=failed)
        os.close(fd)
        temporary = Path(name)
        try:
            permissions.secure(temporary, False)
            with alias.open("rb") as source, temporary.open("r+b") as destination:
                if not os.path.samestat(metadata, os.fstat(source.fileno())):
                    raise OSError(f"日誌在整理期間已變更：{alias}")
                shutil.copyfileobj(source, destination)
                destination.flush()
                os.fsync(destination.fileno())
            current = alias.lstat()
            if (current.st_nlink != 2 or not os.path.samestat(metadata, current)
                    or not os.path.samestat(current, original.lstat())):
                raise OSError(f"日誌在整理期間已變更：{alias}")
            os.replace(temporary, alias)
        finally:
            temporary.unlink(missing_ok=True)


def ensure_music_permissions(path: Path, *, tree: bool = False) -> None:
    """Secure only a caller-selected application-owned directory, without following links."""
    if os.name != "nt":
        return
    global _permissions
    path = path.absolute()
    with _lock:
        if _permissions is None:
            _permissions = _WindowsPermissions()
        existing = path
        while not existing.exists() and existing != existing.parent:
            existing = existing.parent
        if existing.resolve() != existing:
            raise OSError(f"拒絕經由連結調整音樂資料權限：{path}")
        path.mkdir(parents=True, exist_ok=True)
        if path.resolve() != path:
            raise OSError(f"拒絕經由連結調整音樂資料權限：{path}")
        if tree and path not in _migrated:
            if path.name == "rustunes":
                _split_legacy_failed_logs(path, _permissions)
            entries = []
            pending = [path]
            while pending:
                item = pending.pop()
                metadata = item.lstat()
                if getattr(metadata, "st_file_attributes", 0) & 0x400 or item.is_symlink():
                    raise OSError(f"拒絕調整連結的權限：{item}")
                is_directory = item.is_dir()
                entries.append((item, is_directory))
                if len(entries) > 200000:
                    raise OSError("音樂資料項目超過權限整理上限")
                if is_directory:
                    pending.extend(item.iterdir())
            # Secure children first so an interrupted migration can be resumed.
            for item, is_directory in reversed(entries):
                _permissions.secure(item, is_directory)
            _migrated.add(path)
        else:
            _permissions.secure(path, True)

"""Run iPhone Manager in a self-contained Windows desktop window."""

from __future__ import annotations

import os
import socket
import sys
import threading
import time
from pathlib import Path

import uvicorn
from PySide6.QtCore import QStandardPaths, QTimer, QUrl
from PySide6.QtGui import QDesktopServices, QIcon
from PySide6.QtWebEngineCore import QWebEnginePage, QWebEngineProfile, QWebEngineUrlRequestInterceptor
from PySide6.QtWebEngineWidgets import QWebEngineView
from PySide6.QtWidgets import QApplication, QFileDialog, QMainWindow, QMessageBox


ROOT = Path(__file__).resolve().parent
HOST = "127.0.0.1"
FFMPEG_BINS = sorted((ROOT / "ffmpeg").glob("*/bin"), reverse=True)
if FFMPEG_BINS:
    os.environ["PATH"] = os.pathsep.join([str(FFMPEG_BINS[0]), os.environ.get("PATH", "")])


class LocalOnlyPage(QWebEnginePage):
    """Keep the app local; open deliberate external links in the default browser."""

    def chooseFiles(self, mode, old_files, accepted_mime_types):
        parent = QApplication.activeWindow()
        # The music inputs specify accepted audio types. Unrestricted file uploads do not.
        audio_filter = ("音樂檔 (*.mp3 *.m4a *.m4b *.aac *.flac *.wav *.aif *.aiff *.alac)"
                        if accepted_mime_types else "所有檔案 (*)")
        if mode == QWebEnginePage.FileSelectionMode.FileSelectOpenMultiple:
            return QFileDialog.getOpenFileNames(parent, "選取檔案", "", audio_filter)[0]
        if mode == QWebEnginePage.FileSelectionMode.FileSelectOpen:
            name = QFileDialog.getOpenFileName(parent, "選取檔案", "", audio_filter)[0]
            return [name] if name else []
        return super().chooseFiles(mode, old_files, accepted_mime_types)

    def acceptNavigationRequest(self, url: QUrl, navigation_type, is_main_frame: bool) -> bool:
        if url.host() in {"127.0.0.1", "localhost"}:
            return True
        if navigation_type == QWebEnginePage.NavigationType.NavigationTypeLinkClicked:
            QDesktopServices.openUrl(url)
        return False


class BlockDeviceDiscovery(QWebEngineUrlRequestInterceptor):
    """Keep the packaged startup check from calling the device discovery route."""

    def interceptRequest(self, info) -> None:
        if info.requestUrl().path() == "/api/devices":
            info.block(True)


class MainWindow(QMainWindow):
    def __init__(self, url: str, server: uvicorn.Server, startup_check: bool = False) -> None:
        super().__init__()
        self.server = server
        self.setWindowTitle("OpenPhoneDesk | iPhone 管理")
        self.setMinimumSize(960, 640)
        self.resize(1440, 940)
        icon = ROOT / "installer" / "app.ico"
        if not icon.is_file():
            icon = ROOT / "app.ico"
        if icon.is_file():
            self.setWindowIcon(QIcon(str(icon)))

        self.view = QWebEngineView(self)
        if startup_check:
            profile = QWebEngineProfile("startup-check", self)
            self.discovery_blocker = BlockDeviceDiscovery(profile)
            profile.setUrlRequestInterceptor(self.discovery_blocker)
            page = LocalOnlyPage(profile, self.view)
        else:
            page = LocalOnlyPage(self.view)
        page.profile().downloadRequested.connect(self._save_download)
        self.view.setPage(page)
        self.view.load(QUrl(url))
        self.setCentralWidget(self.view)

    def _save_download(self, download) -> None:
        folder = QStandardPaths.writableLocation(QStandardPaths.StandardLocation.DownloadLocation)
        name = Path(download.suggestedFileName()).name or "download"
        target, _ = QFileDialog.getSaveFileName(self, "儲存下載的檔案", str(Path(folder or Path.home()) / name))
        if not target:
            download.cancel()
            return
        path = Path(target)
        download.setDownloadDirectory(str(path.parent))
        download.setDownloadFileName(path.name)
        download.accept()

    def closeEvent(self, event) -> None:
        self.server.should_exit = True
        event.accept()


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind((HOST, 0))
        return int(sock.getsockname()[1])


def _wait_for_server(server: uvicorn.Server, thread: threading.Thread, port: int) -> bool:
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline and thread.is_alive():
        if server.started:
            return True
        time.sleep(0.05)
    return False


def main() -> int:
    startup_check = "--startup-check" in sys.argv
    app = QApplication([] if startup_check else sys.argv)
    app.setApplicationName("OpenPhoneDesk")
    app.setOrganizationName("OpenPhoneDesk contributors")

    from app.system import DATA_DIR

    log_dir = DATA_DIR / "logs"
    log_dir.mkdir(parents=True, exist_ok=True)
    log_file = open(log_dir / "app.log", "a", encoding="utf-8", buffering=1, errors="replace")
    sys.stdout = log_file
    sys.stderr = log_file

    port = _free_port()
    config = uvicorn.Config("app.server:app", host=HOST, port=port, log_level="warning", access_log=False)
    server = uvicorn.Server(config)
    server_thread = threading.Thread(target=server.run, name="iphone-manager-api", daemon=True)
    server_thread.start()

    if not _wait_for_server(server, server_thread, port):
        server.should_exit = True
        server_thread.join(timeout=5)
        if not startup_check:
            QMessageBox.critical(None, "OpenPhoneDesk", "本機服務啟動失敗，請查看應用程式記錄。")
        return 1

    window = MainWindow(f"http://{HOST}:{port}/", server, startup_check=startup_check)
    if startup_check:
        window.view.loadFinished.connect(lambda ok: QTimer.singleShot(1200, app.quit) if ok else app.exit(2))
        QTimer.singleShot(15000, lambda: app.exit(3))
    if startup_check:
        window.show()
    else:
        window.showMaximized()
    result = app.exec()
    server.should_exit = True
    server_thread.join(timeout=5)
    return result


def _run_restore_child() -> None:
    # A windowed PyInstaller executable has no Python console streams by default.
    # Reopen the inherited pipes so the parent can read update progress.
    if sys.platform == "win32" and (sys.stdout is None or sys.stderr is None):
        import ctypes
        import msvcrt
        from ctypes import wintypes

        get_handle = ctypes.windll.kernel32.GetStdHandle
        get_handle.argtypes = [wintypes.DWORD]
        get_handle.restype = wintypes.HANDLE
        handle = get_handle(-11 & 0xffffffff)
        if handle and handle != ctypes.c_void_p(-1).value:
            stream = os.fdopen(msvcrt.open_osfhandle(handle, os.O_WRONLY), "w", encoding="utf-8", buffering=1)
            sys.stdout = sys.stderr = stream
        else:
            sys.stdout = sys.stderr = open(os.devnull, "w", encoding="utf-8")
    from app.restore_runner import main as restore_main

    sys.argv = [sys.argv[0], *sys.argv[2:]]
    restore_main()


if __name__ == "__main__":
    if "--restore-runner" in sys.argv:
        _run_restore_child()
    else:
        raise SystemExit(main())

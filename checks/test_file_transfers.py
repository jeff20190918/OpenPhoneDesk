import asyncio
import unittest
from pathlib import Path
from unittest.mock import AsyncMock, Mock, patch

from app.files import FileBrowser
import desktop


class FileTransferTests(unittest.IsolatedAsyncioTestCase):
    async def test_upload_and_download_stream(self):
        afc = Mock()
        afc.exists = AsyncMock(return_value=False)
        afc.fopen = AsyncMock(return_value=7)
        afc.fwrite = AsyncMock()
        afc.fclose = AsyncMock()
        afc.close = AsyncMock()
        afc.fread = AsyncMock(side_effect=[b"first", b"second", b""])
        browser = FileBrowser(Mock())
        browser._open = AsyncMock(return_value=afc)

        async def chunks():
            yield b"first"
            yield b"second"

        target = await browser.upload("phone", "media", "/Downloads", "test.txt", chunks())
        self.assertEqual(target, "/Downloads/test.txt")
        self.assertEqual(afc.fwrite.await_count, 2)
        self.assertEqual(b"".join([chunk async for chunk in browser.stream("phone", "media", target)]),
                         b"firstsecond")
        self.assertEqual(afc.fclose.await_count, 2)

    async def test_existing_file_is_not_overwritten(self):
        afc = Mock()
        afc.exists = AsyncMock(return_value=True)
        afc.fopen = AsyncMock()
        afc.close = AsyncMock()
        browser = FileBrowser(Mock())
        browser._open = AsyncMock(return_value=afc)

        async def chunks():
            yield b"data"

        with self.assertRaises(FileExistsError):
            await browser.upload("phone", "media", "/", "test.txt", chunks())
        afc.fopen.assert_not_awaited()


class DesktopTransferTests(unittest.TestCase):
    def test_download_uses_selected_destination(self):
        download = Mock()
        download.suggestedFileName.return_value = "test.txt"
        target = str(Path.home() / "chosen.txt")
        with patch.object(desktop, "QFileDialog") as dialog:
            dialog.getSaveFileName.return_value = (target, "")
            desktop.MainWindow._save_download(None, download)
        download.setDownloadDirectory.assert_called_once_with(str(Path(target).parent))
        download.setDownloadFileName.assert_called_once_with("chosen.txt")
        download.accept.assert_called_once()

    def test_cancel_does_not_save(self):
        download = Mock()
        download.suggestedFileName.return_value = "test.txt"
        with patch.object(desktop, "QFileDialog") as dialog:
            dialog.getSaveFileName.return_value = ("", "")
            desktop.MainWindow._save_download(None, download)
        download.cancel.assert_called_once()
        download.accept.assert_not_called()

    def test_multiple_file_picker(self):
        with patch.object(desktop, "QFileDialog") as dialog, patch.object(desktop, "QApplication"):
            dialog.getOpenFileNames.return_value = (["one.txt", "two.txt"], "")
            result = desktop.LocalOnlyPage.chooseFiles(
                None, desktop.QWebEnginePage.FileSelectionMode.FileSelectOpenMultiple, [], [])
        self.assertEqual(result, ["one.txt", "two.txt"])


if __name__ == "__main__":
    unittest.main()

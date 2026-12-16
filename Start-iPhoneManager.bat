@echo off
cd /d "%~dp0"
set "PATH=%~dp0ffmpeg\bin;%PATH%"
start "" "%~dp0\python\pythonw.exe" "%~dp0\run.py"


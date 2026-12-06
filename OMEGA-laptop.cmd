@echo off
rem Double-click entry point for the OMEGA laptop interface.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0launch_laptop.ps1" %*
if errorlevel 1 pause

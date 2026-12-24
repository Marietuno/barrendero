@echo off
rem Compila Barrendero y deja Barrendero.exe en esta misma carpeta
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -Command ". .\entorno.ps1; cargo build --release; if ($?) { Copy-Item target\release\barrendero.exe .\Barrendero.exe -Force; Write-Host 'Listo: Barrendero.exe actualizado' }"
pause

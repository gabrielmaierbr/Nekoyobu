@echo off
rem Os dados continuam.
cd /d "%~dp0"
if exist nekoyobu-servidor.exe (
  nekoyobu-servidor.exe atualizar
) else if exist bandolargo-servidor.exe (
  bandolargo-servidor.exe atualizar
) else (
  call :docker & rem .................................................
)
pause
exit /b
:docker
rem No Docker, o nome novo e outra imagem. Se ela ja existe, o compose.yml passa a usa-la.
docker pull -q ghcr.io/gabrielmaierbr/nekoyobu-servidor:latest >nul 2>&1 && powershell -NoProfile -Command "(Get-Content compose.yml -Raw).Replace('gabrielmaierbr/bandolargo-servidor:latest','gabrielmaierbr/nekoyobu-servidor:latest') | Set-Content compose.yml -NoNewline"
rem O compose.yml novo usa a pasta data. Quem ainda tem a dados, o nome de antes, passa para ela.
findstr /c:"./data:/data" compose.yml >nul && if exist dados\servidor.toml if not exist data\servidor.toml (
  docker compose down
  rmdir data 2>nul
  ren dados data
)
docker compose pull && docker compose up -d && docker image prune -f
exit /b

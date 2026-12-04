@echo off
setlocal EnableExtensions DisableDelayedExpansion
if /i "%~1"=="pareto-residency" shift
if /i "%~1"=="-Language" (
  if "%~2"=="" goto usage
  set "YOTIKZ_MENU_LANGUAGE=%~2"
  shift
  shift
)
if not "%~1"=="" goto usage
if not defined YOTIKZ_GAME_DIR set "YOTIKZ_GAME_DIR=%~dp0..\NVIDIA.Xbox.v1.0.2.1"
if not exist "%YOTIKZ_GAME_DIR%\game_scarlett_master.exe" (
  call :show_error "launcher.batch.game_missing" "Set YOTIKZ_GAME_DIR to your own dump folder containing game_scarlett_master.exe."
  exit /b 2
)
set "runner=%~dp0yotikz-3d-rtx-pareto-residency.exe"
if not exist "%runner%" set "runner=%~dp0target\release\yotikz.exe"
if not exist "%runner%" (
  call :show_error "launcher.batch.runner_missing" "Extract the Windows release or run cargo build --release --locked -p yotikz."
  exit /b 2
)
if not defined YOTIKZ_AMBIENT_AIR set "YOTIKZ_AMBIENT_AIR=1.5"
if not defined YOTIKZ_CACHE_DIR if defined YOTIKZ_HOME set "YOTIKZ_CACHE_DIR=%YOTIKZ_HOME%\cache-pareto"
if not defined YOTIKZ_CACHE_DIR set "YOTIKZ_CACHE_DIR=%LOCALAPPDATA%\Yotikz\cache-pareto"
if not defined YOTIKZ_TEXTURE_NO_WAIT set "YOTIKZ_TEXTURE_NO_WAIT=1"
if not defined YOTIKZ_RELAY set "YOTIKZ_RELAY=2"
if not defined YOTIKZ_WIDE_BACK set "YOTIKZ_WIDE_BACK=1"
if not defined YOTIKZ_CARD_REHASH_RUNS set "YOTIKZ_CARD_REHASH_RUNS=1"
if not defined YOTIKZ_JOIN_COPIES set "YOTIKZ_JOIN_COPIES=1"
if not defined YOTIKZ_INDIRECT_WINDOW set "YOTIKZ_INDIRECT_WINDOW=1"
if not defined YOTIKZ_RELAY_COPY set "YOTIKZ_RELAY_COPY=1"
if not defined YOTIKZ_CARD_STEPS set "YOTIKZ_CARD_STEPS=2"
if not defined YOTIKZ_INDIRECT_BATCH set "YOTIKZ_INDIRECT_BATCH=2"
if not defined YOTIKZ_MAP_THREADS set "YOTIKZ_MAP_THREADS=1"
if not defined YOTIKZ_CARD_AWAKE set "YOTIKZ_CARD_AWAKE=0"
if not defined YOTIKZ_SHOW_AFTER set "YOTIKZ_SHOW_AFTER=1"
if not defined YOTIKZ_AMBIENT set "YOTIKZ_AMBIENT=0.8"
if not defined YOTIKZ_THIN set "YOTIKZ_THIN=1"
if not defined YOTIKZ_JOIN_PARTS set "YOTIKZ_JOIN_PARTS=8"
if not defined YOTIKZ_UPLOAD_AHEAD set "YOTIKZ_UPLOAD_AHEAD=1"
if not defined YOTIKZ_LEVELS_ON_DEMAND set "YOTIKZ_LEVELS_ON_DEMAND=1"
if not defined YOTIKZ_CARD_BUFFERS_MIN_KB set "YOTIKZ_CARD_BUFFERS_MIN_KB=64"
if not defined YOTIKZ_LOG if not defined RUST_LOG set "YOTIKZ_LOG=warn"
"%runner%" run "%YOTIKZ_GAME_DIR%\game_scarlett_master.exe" --console series-s --execute
exit /b %errorlevel%

:usage
call :show_error "launcher.batch.usage" "Usage: Play-Yotikz.cmd [pareto-residency] [-Language LANG]"
exit /b 2

:show_error
if not exist "%~dp0scripts\locale.ps1" goto fallback_error
if not exist "%~dp0locales\en.json" goto fallback_error
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\locale.ps1" -YotikzKey "%~1"
exit /b

:fallback_error
echo %~2 1>&2
exit /b

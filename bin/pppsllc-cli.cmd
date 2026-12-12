@echo off
rem Run the Dockerized PPPSLLC CLI (pppsllc-cli). Works from anywhere; put input files in
rem <repo>\data and refer to them by name - downloads land there too.
rem
rem   .\bin\pppsllc-cli yt mp3 "https://www.youtube.com/watch?v=..."
rem   .\bin\pppsllc-cli convert clip.mov --to mp4
rem
rem The container can only see one folder. Pass a full path to a file or folder
rem and that folder is mounted automatically, so this works as typed:
rem
rem   .\bin\pppsllc-cli img-convert D:\Video\game --to png
rem
rem --data <dir> does the same explicitly, for when there is no path to go on.
rem
rem Everything below is written as single statements rather than ( blocks ):
rem inside a block cmd expands %VAR% while parsing, before any call in the same
rem block has run, so a value set by that call would be read one step stale.
setlocal
rem %0 shifts along with the rest, so remember where we live first.
set "HERE=%~dp0"
set "MOUNT="
if /I not "%~1"=="--data" goto scan
if not exist "%~f2\" (
    echo pppsllc-cli: no such directory: %~2 1>&2
    exit /b 1
)
call :strip_slash "%~f2"
set "MOUNT=%STRIPPED%"
shift
shift
goto build

rem Pass one: find the folder the arguments point at, if any.
:scan
call :find_mount %*
if errorlevel 1 exit /b 1
if defined MOUNT echo pppsllc-cli: working in %MOUNT% 1>&2

rem Pass two: rebuild the arguments, naming those paths the way the container
rem will see them. %* keeps the originals even after a shift, so this is by hand.
rem The quotes below must stay as they are: wrapping the whole assignment in
rem quotes instead would break pairing and let a & in a URL split the line.
:build
set ARGS=
:next
if "%~1"=="" goto run
set "ARG=%~1"
if not defined MOUNT goto keep
call :is_abs "%~1"
if not defined ABS goto keep
if not exist "%~1\" goto build_file
call :strip_slash "%~f1"
if /I not "%STRIPPED%"=="%MOUNT%" goto keep
set "ARG=."
goto keep
:build_file
if not exist "%~1" goto keep
call :strip_slash "%~dp1"
if /I not "%STRIPPED%"=="%MOUNT%" goto keep
set "ARG=%~nx1"
:keep
set ARGS=%ARGS% "%ARG%"
shift
goto next

:run
if defined MOUNT set "TOOLBOX_DATA=%MOUNT%"
docker compose -f "%HERE%..\docker-compose.yml" run --rm --build pppsllc-cli%ARGS%
exit /b %errorlevel%

rem Every argument naming a file or folder on this machine has to sit in the
rem same place - the container gets one mount.
:find_mount
if "%~1"=="" exit /b 0
call :is_abs "%~1"
if not defined ABS goto find_next
set "FOUND="
if not exist "%~1\" goto find_file
call :strip_slash "%~f1"
set "FOUND=%STRIPPED%"
goto find_check
:find_file
if not exist "%~1" goto find_next
call :strip_slash "%~dp1"
set "FOUND=%STRIPPED%"
:find_check
if not defined FOUND goto find_next
if not defined MOUNT goto find_set
if /I "%FOUND%"=="%MOUNT%" goto find_next
echo pppsllc-cli: %MOUNT% and %FOUND% are different folders and the container 1>&2
echo pppsllc-cli: only sees one. Work on one folder at a time. 1>&2
exit /b 1
:find_set
set "MOUNT=%FOUND%"
:find_next
shift
goto find_mount

rem Only full paths count, so a bare word like the png in `--to png` is never
rem mistaken for a folder that happens to exist in the current directory.
:is_abs
set "ABS="
set "CAND=%~1"
if "%CAND:~1,1%"==":" set "ABS=1"
if "%CAND:~0,2%"=="\\" set "ABS=1"
exit /b 0

rem %~dp<n> ends in a backslash, and tab completion adds one to folders; drop it so
rem paths compare equal and the mount is a path Compose is happy with. A drive root
rem keeps its slash: E:\ is the drive, E: is "wherever I was on E:".
:strip_slash
set "STRIPPED=%~1"
if not "%STRIPPED:~-1%"=="\" exit /b 0
if "%STRIPPED:~-2,1%"==":" exit /b 0
set "STRIPPED=%STRIPPED:~0,-1%"
exit /b 0

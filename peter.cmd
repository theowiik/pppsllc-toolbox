@echo off
rem Run the Dockerized peter-cli. Works from anywhere; put input files in
rem <repo>\data and refer to them by name - downloads land there too.
rem
rem   .\peter yt mp3 "https://www.youtube.com/watch?v=..."
rem   .\peter convert clip.mov --to mp4
docker compose -f "%~dp0docker-compose.yml" run --rm --build peter-cli %*

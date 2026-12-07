@echo off
cd /d "%~dp0"
cargo run --release --bin rukh_cli -- bench 8
pause

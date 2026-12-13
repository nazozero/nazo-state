#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$2" && pwd)
cd "$1"
mkdir prior42; cd prior42
cp "$tools"/{change.py,extra.rs,prior.sh} .
git -C "$repo" archive --format=tar -o "$PWD/prior.tar" ee55518f7e1826ff4da8a54ae9202e2cef74d566 -- crates/nazo-state-server/src/{embedded/argv_tests.rs,resp/args_contract_tests.rs,resp/borrowed_args_tests.rs}
bash prior.sh

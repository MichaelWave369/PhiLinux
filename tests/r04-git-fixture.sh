#!/usr/bin/env bash
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/home" "$tmp/template" "$tmp/repo"
cd "$tmp/repo"
g=$(command -v git)
case "$g" in /*) ;; *) exit 2 ;; esac
GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null HOME="$tmp/home" "$g" init -q --template="$tmp/template" .
GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null HOME="$tmp/home" "$g" -c core.hooksPath="$tmp/template" -c core.fsmonitor=false -c credential.helper= status --porcelain=v1 --untracked-files=no > "$tmp/out"
test ! -s "$tmp/out"
printf '%s\n' 'CI-only benign Git status: empty expected output; no runtime authority.'

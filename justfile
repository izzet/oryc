set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

default:
    @just --list

setup:
    pnpm install --frozen-lockfile

dev:
    pnpm dev

check:
    pnpm validate

package:
    pnpm package

install:
    node tools/desktop.mjs install

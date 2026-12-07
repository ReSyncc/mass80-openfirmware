#!/bin/sh
# scripts/release.sh app|fw [--remote NAME] [--commit REV] [--dry-run] : tag a version and push the tag.
#
# Versions are tags, one kind per part:
#
#   app-X.Y.Z   the desktop app, MASS80 Manager; X.Y.Z is "version" in host/ui/src-tauri/tauri.conf.json
#   fw-X.Y.Z    the keyboard firmware, m80fw; X.Y.Z is PROJECT_VER in firmware/CMakeLists.txt, and
#               releases/firmware/X.Y.Z/ must be committed (scripts/release-firmware.sh puts it there)
#
# Pushing the tag starts the Builds workflow (.github/workflows/build.yml, docs/BUILDS.md), which builds the files and
# makes a DRAFT GitHub release; nothing is public until that draft is published by hand. This script builds nothing
# and touches no keyboard.
#
# It refuses when: the checkout has changes; the commit is not on the remote's main; the tag exists on the remote;
# the versions in the commit do not agree (app: tauri.conf.json, package.json and Cargo.toml).
#
#   --remote NAME   the remote to push to (default: origin)
#   --commit REV    the commit to tag (default: HEAD). The tag is made on the remote only, not in this repository, so
#                   a repository that keeps other tags of the same name is left alone.
#   --dry-run       every check, then print what would be pushed
set -eu

usage() { sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }
die() { echo "release.sh: $*" >&2; exit 1; }

kind=
remote=origin
rev=HEAD
dry=0
while [ $# -gt 0 ]; do
    case $1 in
        app|fw) [ -z "$kind" ] || usage; kind=$1 ;;
        --remote) [ $# -ge 2 ] || usage; remote=$2; shift ;;
        --commit) [ $# -ge 2 ] || usage; rev=$2; shift ;;
        --dry-run) dry=1 ;;
        *) usage ;;
    esac
    shift
done
[ -n "$kind" ] || usage

cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || die "the checkout has changes: commit or stash them first"
commit=$(git rev-parse --verify --quiet "$rev^{commit}") || die "no commit '$rev'"
git remote get-url "$remote" > /dev/null 2>&1 || die "no remote '$remote'"

# a file of the commit being tagged, not of the working tree
show() { git show "$commit:$1" 2> /dev/null || die "$1 is not in $commit"; }
json_version() { show "$1" | sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' | head -1; }

case $kind in
    app)
        ver=$(json_version host/ui/src-tauri/tauri.conf.json)
        pkg=$(json_version host/ui/package.json)
        crate=$(show host/ui/src-tauri/Cargo.toml | sed -n 's/^version = "\([^"]*\)"$/\1/p' | head -1)
        [ -n "$ver" ] || die "no version in host/ui/src-tauri/tauri.conf.json"
        [ "$pkg" = "$ver" ] || die "host/ui/package.json says $pkg, tauri.conf.json says $ver"
        [ "$crate" = "$ver" ] || die "host/ui/src-tauri/Cargo.toml says $crate, tauri.conf.json says $ver"
        what="MASS80 Manager $ver"
        ;;
    fw)
        ver=$(show firmware/CMakeLists.txt | sed -n 's/^set(PROJECT_VER "\([^"]*\)")$/\1/p')
        [ -n "$ver" ] || die "no PROJECT_VER in firmware/CMakeLists.txt"
        for f in m80fw.bin m80fw.bin.json; do
            git cat-file -e "$commit:releases/firmware/$ver/$f" 2> /dev/null ||
                die "releases/firmware/$ver/$f is not committed: scripts/release-firmware.sh first"
        done
        what="m80fw $ver"
        ;;
esac
case $ver in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) die "'$ver' is not a version X.Y.Z" ;;
esac
tag=$kind-$ver

git fetch --quiet "$remote" main || die "cannot fetch main from '$remote'"
git merge-base --is-ancestor "$commit" FETCH_HEAD ||
    die "$(git rev-parse --short "$commit") is not on $remote's main: push it first"
if [ -n "$(git ls-remote --tags "$remote" "refs/tags/$tag")" ]; then
    die "the tag $tag exists on '$remote': a released version keeps its tag, raise the version instead"
fi

short=$(git rev-parse --short "$commit")
if [ "$dry" = 1 ]; then
    echo "would push the tag $tag ($what) at $short to '$remote'"
    exit 0
fi
git push "$remote" "$commit:refs/tags/$tag"
echo "pushed the tag $tag ($what) at $short to '$remote'."
echo "The Builds workflow now makes a draft release: publish it by hand when the run is green (docs/BUILDS.md)."

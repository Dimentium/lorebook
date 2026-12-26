#!/usr/bin/env bash
# Finish the fork's draft from the same tag as the Linux builds.
set -euo pipefail

repo=Dimentium/lorebook
export GH_REPO=$repo
[[ $# == 1 && $1 == v* ]] || { echo "usage: $0 v<version>" >&2; exit 1; }
tag=$1
commit=$(git rev-parse --verify "refs/tags/$tag^{commit}")
remote=$(gh api "repos/$repo/commits/$tag" --jq .sha)
[[ $commit == "$remote" ]] || { echo "Local and remote tags disagree: $tag" >&2; exit 1; }

assets=$(gh release view "$tag" --json isDraft,assets --jq 'select(.isDraft) | .assets[].name')
for arch in aarch64 x86_64; do
    archive="lb-$tag-$arch-unknown-linux-gnu.tar.gz"
    for file in "$archive" "$archive.sha256"; do
        grep -Fxq "$file" <<< "$assets" || { echo "Expected a draft with $file" >&2; exit 1; }
    done
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/src" "$work/dist"
git archive "$commit" | tar -xf - -C "$work/src"
cd "$work/src"
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked -p lorebook --target "$target" --target-dir "$work/target"
    name="lb-$tag-$target"
    mkdir "$work/dist/$name"
    cp "$work/target/$target/release/lb" LICENSE README.md CHANGELOG.md "$work/dist/$name/"
    (cd "$work/dist" && COPYFILE_DISABLE=1 tar -czf "$name.tar.gz" "$name" && shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256")
done

# A retry can replace a partial upload, but never a published release.
[[ $(gh release view "$tag" --json isDraft --jq .isDraft) == true ]] || { echo "Not a draft: $tag" >&2; exit 1; }
gh release upload "$tag" "$work"/dist/*.tar.gz* --clobber
gh release edit "$tag" --draft=false

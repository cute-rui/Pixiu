#!/usr/bin/env bash
# Publish the complete, flat set of verified packages from main.
set -euo pipefail

assets="${1:?asset directory is required}"
repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
sha="${GITHUB_SHA:?GITHUB_SHA is required}"
tag=prerelease
version="${PIXIU_VERSION_NAME:?missing package version}"
build="${GITHUB_RUN_NUMBER:?missing build number}"
title="Pixiu $version"
ref="${GITHUB_REF:-}"
server="${GITHUB_SERVER_URL:-https://github.com}"

if [ "$ref" != "refs/heads/main" ]; then
  echo "Ref ${ref:-unknown} is not main. The rolling prerelease is unchanged."
  exit 0
fi

packages=(
  pixiu-linux-amd64.tar.gz pixiu-darwin-arm64.tar.gz pixiu-windows-amd64.zip
  pixiu-android-arm64-v8a.apk pixiu-android-x86_64.apk
  Pixiu-unsigned.ipa Pixiu-simulator.zip
)
shopt -s dotglob nullglob
files=("$assets"/*)
if [ "${#files[@]}" -ne "${#packages[@]}" ]; then
  echo "Expected exactly ${#packages[@]} packages in $assets" >&2
  exit 1
fi
for name in "${packages[@]}"; do
  if [[ ! -f "$assets/$name" || ! -s "$assets/$name" || -L "$assets/$name" ]]; then
    echo "Missing or invalid package: $name" >&2
    exit 1
  fi
done
(
  cd "$assets"
  sha256sum "${packages[@]}" > SHA256SUMS
  sha256sum -c SHA256SUMS
)
files+=("$assets/SHA256SUMS")

tip=$(gh api "repos/${repo}/commits/main" --jq .sha)
if [ "$tip" != "$sha" ]; then
  echo "main is ${tip}; this run packaged ${sha}. Leaving the rolling prerelease in place."
  exit 0
fi

notes=$(mktemp)
trap 'rm -f "$notes"' EXIT
cat >"$notes" <<EOF
<!-- pixiu-build $version $build -->
Rolling prerelease of main at \`${sha}\`.

${server}/${repo}/commit/${sha}

The \`${tag}\` tag tracks this commit and replaces the previous main prerelease.

Extract the desktop archive to a permanent folder before starting Pixiu. It includes the Rust app, CLI and headless NetBird and Mihomo. Desktop packages are not notarized or publisher-signed.

Choose one signed Android APK for your CPU. The unsigned iOS IPA requires your own signing profiles for the app and VPN extension. The simulator archive is for Apple Silicon Macs.

All builds and smoke tests completed before publishing. Verify downloads against SHA256SUMS.

## Assets
EOF
for path in "${files[@]}"; do
  printf -- '- %s\n' "${path##*/}" >>"$notes"
done

if [ "${DRY_RUN:-}" = "1" ]; then
  echo "dry-run: would publish ${tag} at ${sha}"
  printf '%s\n' "${files[@]}"
  cat "$notes"
  exit 0
fi

publish_once() {
  local existing="" status=""
  if existing=$(gh release view "$tag" --repo "$repo" --json targetCommitish --jq .targetCommitish 2>/dev/null); then
    if [ "$existing" = "$sha" ]; then
      gh release upload "$tag" --repo "$repo" --clobber "${files[@]}" || return 1
      gh release edit "$tag" --repo "$repo" --title "$title" --notes-file "$notes" --latest=false
      return $?
    fi
    # ahead means this build is newer than the published prerelease.
    status=$(gh api "repos/${repo}/compare/${existing}...${sha}" --jq .status) || return 1
    if [ "$status" != "ahead" ]; then
      echo "prerelease ${tag} is ${existing}, which is not older than ${sha} (${status}). Leaving it unchanged."
      exit 0
    fi
    echo "prerelease ${tag} is ${existing}, older than ${sha}. Replacing it."
    gh release delete "$tag" --repo "$repo" --yes --cleanup-tag || return 1
  fi
  gh release create "$tag" \
    --repo "$repo" \
    --target "$sha" \
    --title "$title" \
    --prerelease \
    --latest=false \
    --notes-file "$notes" \
    "${files[@]}"
}

attached=0
for attempt in 1 2 3 4 5; do
  if publish_once; then
    attached=1
    break
  fi
  sleep "$attempt"
done
if [ "$attached" -ne 1 ]; then
  echo "Could not attach assets to ${tag}." >&2
  exit 1
fi

# gh release view --json has no isLatest on the GitHub-hosted CLI.
# /releases/latest is the stable latest and 404s when every release is a prerelease.
meta=$(gh api "repos/${repo}/releases/tags/${tag}" \
  --jq '[.html_url, .prerelease, .draft, .target_commitish] | @tsv')
IFS=$'\t' read -r url is_pre is_draft target_sha <<< "$meta"
latest_tag=$(gh api "repos/${repo}/releases/latest" --jq .tag_name 2>/dev/null || true)

if [ "$is_pre" != "true" ] || [ "$is_draft" != "false" ] || [ "$target_sha" != "$sha" ] || [ "$latest_tag" = "$tag" ]; then
  echo "Published release is not the rolling main prerelease (${meta} latest=${latest_tag})." >&2
  exit 1
fi

echo "Published ${url}"

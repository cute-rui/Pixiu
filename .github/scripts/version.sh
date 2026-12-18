#!/usr/bin/env bash
# Package metadata follows the same workspace version and commit as pixiu-core.
set -euo pipefail
version=$(tr -d '\r' < native/Cargo.toml | sed -n 's/^version = "\([0-9.]*\)"$/\1/p')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$GITHUB_SHA" =~ ^[0-9a-f]{40}$ ]]
name="$version+${GITHUB_SHA:0:7}"
# The previous Android host shipped development builds with versionCode 9999.
{
  echo "PIXIU_VERSION=$version"
  echo "PIXIU_VERSION_NAME=$name"
  echo "ORG_GRADLE_PROJECT_versionName=$name"
  echo "ORG_GRADLE_PROJECT_versionCode=$((10000 + GITHUB_RUN_NUMBER))"
} >> "$GITHUB_ENV"

# shellcheck shell=bash

if [ "$#" -ne 2 ]; then
  echo "usage: magpie-plugin-updater <file relative to the repository root> <package>" >&2
  exit 1
fi

file="$(git rev-parse --show-toplevel)/$1"
package="$2"
dist="https://raw.githubusercontent.com/magpie-community/plugins/dist"

read_attr() {
  sed -n "s|^[[:space:]]*$1 = \"\([^\"]*\)\";.*|\1|p" "${file}" | head -n1
}

current="$(read_attr version)"
if [ -z "${current}" ]; then
  echo "${package}: could not read version from ${file}" >&2
  exit 1
fi

# the dist branch's index names every packed version with its tarball and sha512
index="$(curl -fsSL "${dist}/index.json")"
latest="$(jq -r --arg p "${package}" '.packages[$p].latest // empty' <<<"${index}")"
if [ -z "${latest}" ]; then
  echo "${package}: no latest version in ${dist}/index.json" >&2
  exit 1
fi

if [ "${latest}" = "${current}" ]; then
  echo "${package}: already at ${current}"
  exit 0
fi

if [ "$(printf '%s\n%s\n' "${current}" "${latest}" | sort -V | tail -n1)" != "${latest}" ]; then
  echo "${package}: latest ${latest} in the index is older than ${current}" >&2
  exit 1
fi

tarball="$(jq -r --arg p "${package}" --arg v "${latest}" '.packages[$p].versions[$v].file // empty' <<<"${index}")"
integrity="$(jq -r --arg p "${package}" --arg v "${latest}" '.packages[$p].versions[$v].integrity // empty' <<<"${index}")"
expected="tgz/$(sed 's|^@||; s|/|-|' <<<"${package}")-${latest}.tgz"
if [ "${tarball}" != "${expected}" ]; then
  echo "${package}: the index names ${tarball:-no tarball} for ${latest}, plugin.nix builds ${expected}" >&2
  exit 1
fi
if [ -z "${integrity}" ]; then
  echo "${package}: the index names no integrity for ${latest}" >&2
  exit 1
fi

url="${dist}/${tarball}"
hash="$(nix store prefetch-file --json --hash-type sha512 "${url}" | jq -r '.hash')"
if [ "${hash}" != "${integrity}" ]; then
  echo "${package}: ${url} hashes to ${hash}, the index says ${integrity}" >&2
  exit 1
fi

sed -i \
  -e "s|^\([[:space:]]*\)version = \"${current//./\\.}\";|\1version = \"${latest}\";|" \
  -e "s|^\([[:space:]]*\)hash = \"[^\"]*\";|\1hash = \"${hash}\";|" \
  "${file}"

if [ "$(read_attr version)" != "${latest}" ]; then
  echo "${package}: failed to write version ${latest} to ${file}" >&2
  exit 1
fi

echo "${package}: ${current} -> ${latest}"

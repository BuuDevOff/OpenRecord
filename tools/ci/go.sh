#!/usr/bin/env bash
# Check the Go kit for plugins, its templates and the plugin of the tests:
# format, vet, and the kit's own tests. Downloads nothing.
#
#   bash tools/ci/go.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
export GOPROXY=off GOTOOLCHAIN=local GOWORK=off

folders=(sdk/go templates/plugins/go crates/plugins/tests/fixtures/go-plugin)
unformatted=$(gofmt -l "${folders[@]}")
if [ -n "$unformatted" ]; then
  echo "gofmt would change:" >&2
  echo "$unformatted" >&2
  exit 1
fi
for module in sdk/go templates/plugins/go/*/ crates/plugins/tests/fixtures/go-plugin; do
  echo "go vet: $module"
  (cd "$module" && go vet ./...)
done
(cd sdk/go && go test ./...)

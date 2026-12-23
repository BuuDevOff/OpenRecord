#!/usr/bin/env bash
# Protect the main branch (TASK.md 1.7b): the checks of ci.yml and
# deny.yml must pass, nobody may force push to main or delete it. Run
# by the owner, once, signed in to gh with admin rights on the repository:
#
#   bash tools/github/protect-main.sh          # show what would be set
#   bash tools/github/protect-main.sh --apply  # set it
#   bash tools/github/protect-main.sh --remove # take it away again
#
# Read this first: a required check must have passed on a commit before it
# reaches main, so a direct `git push` to main is refused from then on,
# and every change goes through a pull request. Set it once no one pushes
# straight to main any more. No review is asked, since the project has one
# maintainer and nobody can approve their own pull request.
set -euo pipefail

repository=${GH_REPO:-BuuDevOff/OpenRecord}
endpoint="repos/$repository/branches/main/protection"

# The names the jobs report, as in .github/workflows/ci.yml and deny.yml.
# The first one passes only when every job of ci.yml did, tests included.
read -r -d '' rules <<'JSON' || true
{
  "required_status_checks": {
    "strict": false,
    "contexts": [
      "ci (every job)",
      "cargo check / fmt / clippy (ubuntu-latest)",
      "cargo check / fmt / clippy (windows-latest)",
      "cargo check / fmt / clippy (macos-latest)",
      "cargo-deny (licenses, advisories, sources)",
      "cargo-audit (RustSec advisories)"
    ]
  },
  "enforce_admins": true,
  "required_pull_request_reviews": null,
  "restrictions": null,
  "allow_force_pushes": false,
  "allow_deletions": false
}
JSON

case "${1:-}" in
  --apply)
    printf '%s' "$rules" | gh api --method PUT "$endpoint" --input - \
      --jq '{checks: .required_status_checks.contexts, force_pushes: .allow_force_pushes.enabled, deletions: .allow_deletions.enabled}'
    ;;
  --remove)
    gh api --method DELETE "$endpoint"
    echo "main of $repository is not protected any more"
    ;;
  "")
    echo "Would set on main of $repository:"
    printf '%s\n' "$rules"
    ;;
  *)
    sed -n '2,8p' "$0" >&2
    exit 2
    ;;
esac

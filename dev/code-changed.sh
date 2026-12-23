#!/bin/sh
# Prints code=false when a pull request only touches Markdown or docs/, or when a push merges exactly the tree
# a pull request's CI passed within MAX_AGE_HOURS (24); else code=true. Any doubt prints code=true.
# Run on the PR's merge commit (fetch-depth 2): its first parent is the base it merges into.
# A push needs GH_TOKEN (actions and pull-requests read), REPO and SHA.
set -eu

api() {
  curl -fsS --max-time 15 --retry 2 -H "Authorization: Bearer $GH_TOKEN" \
    -H "Accept: application/vnd.github+json" "https://api.github.com/$1"
}

already_tested() {
  [ -n "${GH_TOKEN:-}" ] && [ -n "${REPO:-}" ] && [ -n "${SHA:-}" ] || return 1
  pr=$(api "repos/$REPO/commits/$SHA/pulls" | jq -r --arg sha "$SHA" '[.[] | select(.merge_commit_sha == $sha)][0].number // empty')
  [ -n "$pr" ] || return 1
  head=$(api "repos/$REPO/pulls/$pr" | jq -r '.head.sha // empty')
  [ -n "$head" ] || return 1
  tree=$(api "repos/$REPO/git/commits/$SHA" | jq -r '.tree.sha // empty')
  head_tree=$(api "repos/$REPO/git/commits/$head" | jq -r '.tree.sha // empty')
  [ -n "$tree" ] && [ "$tree" = "$head_tree" ] || return 1
  max=$((${MAX_AGE_HOURS:-24} * 3600))
  green=$(api "repos/$REPO/actions/workflows/ci.yml/runs?head_sha=$head&event=pull_request&status=success" |
    jq --argjson max "$max" '[.workflow_runs[] | select(now - (.updated_at | fromdateiso8601) < $max)] | length')
  [ "${green:-0}" -gt 0 ] || return 1
  echo "PR #$pr head $(printf '%.7s' "$head") has this exact tree and passed CI within ${MAX_AGE_HOURS:-24} h" >&2
}

case "${EVENT:-}" in
  pull_request)
    others=$(git diff --name-only HEAD^1 HEAD | grep -v -E '(\.md$|^docs/)' || true)
    if [ -n "$others" ]; then
      echo "code=true"
    else
      echo "code=false"
    fi
    ;;
  push)
    if already_tested; then
      echo "code=false"
    else
      echo "code=true"
    fi
    ;;
  *)
    echo "code=true"
    ;;
esac

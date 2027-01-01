#!/bin/bash
# Compare the working tree (including local edits) with a Git revision.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
    cat <<'EOF'
Usage: ./scripts/bench.sh [REVISION]

With no arguments, fetch and compare against origin/main. Pass a local
revision (a tag, commit, branch or HEAD~5) to skip fetching.
Use TTY_BENCH_ONLY=startup,sustained,paste to run a subset of the suite.
Available cases: startup, latency, sustained, flood, paste.
EOF
}

if (( $# > 1 )); then
    usage >&2
    exit 2
fi
if (( $# == 1 )); then
    case $1 in
        -h|--help) usage; exit 0 ;;
        ""|-*) usage >&2; exit 2 ;;
    esac
fi
suite='(startup|latency|sustained|flood|paste)'
if [[ -n ${TTY_BENCH_ONLY:-} && ! $TTY_BENCH_ONLY =~ ^$suite(,$suite)*$ ]]; then
    echo "Invalid TTY_BENCH_ONLY." >&2
    usage >&2
    exit 2
fi

if ! command -v cargo >/dev/null; then
    if [[ -z ${IN_NIX_SHELL:-} ]] && command -v nix >/dev/null; then
        exec nix develop --no-write-lock-file --command bash scripts/bench.sh "$@"
    fi
    echo "Install Rust or run this command in nix develop." >&2
    exit 1
fi

if (( $# == 0 )); then
    echo "Fetching origin/main..."
    if ! git fetch --no-tags --no-write-fetch-head --no-recurse-submodules origin \
        '+refs/heads/main:refs/remotes/origin/main'; then
        echo "Fetch failed. To use the last fetched commit, run ./scripts/bench.sh origin/main" >&2
        exit 1
    fi
    set -- refs/remotes/origin/main
fi
if ! base=$(git rev-parse --verify --quiet --end-of-options "${1}^{commit}"); then
    echo "No local commit for '$1'. Check the revision or fetch it first." >&2
    exit 2
fi
current=$(git rev-parse --verify HEAD)
echo "Base     $base ($1)"
echo "Current  $current (working tree, including local edits)"

# A different rust-toolchain.toml in the archive should not switch compilers.
if command -v rustup >/dev/null && [[ $(command -v cargo) -ef $(command -v rustup) ]]; then
    active=$(rustup show active-toolchain)
    export RUSTUP_TOOLCHAIN=${active%% *}
fi
rustc --version

# Keep this run's executables fixed even if another run rebuilds the same targets.
mkdir -p target/bench
pair=$(mktemp -d target/bench/pair.XXXXXXXX)
source_dir=
trap 'rm -rf "$source_dir" "$pair"' EXIT

# Extract outside the checkout so the base uses its own .cargo/config.toml.
# Ignore archived mtimes so switching to an older revision invalidates Cargo's cache.
source_dir=$(mktemp -d "${TMPDIR:-/tmp}/termitype-base.XXXXXXXX")
git archive "$base" | tar -xmf - -C "$source_dir"

root=$PWD
(
    cd "$source_dir"
    cargo build --locked --release --bin termitype --target-dir "$root/target/bench/base"
)
cp target/bench/base/release/termitype "$pair/base"
cargo build --locked --release --bin termitype --target-dir target/bench/current
cp target/bench/current/release/termitype "$pair/current"

# Bench dependencies can change the features of the app that Cargo builds with them.
# Give the driver its own cache and leave the user's target/release alone.
cargo bench --locked --bench tty --target-dir target/bench/driver -- --compare \
    base="$pair/base" current="$pair/current"

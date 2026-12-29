#!/bin/bash
# Compile all native dependencies against the oldest supported glibc, even
# when GitHub updates its host image. Test the result on both OS versions.
set -euo pipefail
out=$PWD/target/compact
mkdir -p "$out"
docker run --rm -v "$PWD:/src:ro" -v "$out:/out" \
  -v "$(rustc --print sysroot):/toolchain:ro" -w /src \
  -e QUICKCROP_VERSION -e CARGO_INCREMENTAL=0 -e DEBIAN_FRONTEND=noninteractive \
  ubuntu:22.04 bash -euc '
    apt-get update -qq
    apt-get install -y --no-install-recommends build-essential ca-certificates cmake pkg-config
    export PATH="/toolchain/bin:$PATH" CARGO_TARGET_DIR=/build
    cargo build --locked --profile compact --no-default-features
    /build/compact/quickcrop --version
    install -m755 /build/compact/quickcrop /out/quickcrop
  '
"$out/quickcrop" --version

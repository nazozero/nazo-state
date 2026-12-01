#!/bin/sh
set -eu
cd /work/atomic82
mkdir -p run-pilot
for cfg in 'redis changing_write 128 --wire-mset 2' 'valkey write 640 --wire-del 2' 'nazo-wire write 640 --wire-del 1'; do
  set -- $cfg
  arm=$1 work=$2 keys=$3
  shift 3
  case $arm in
    redis) server=/work/multi81/refs/redis-source/src/redis-server ;;
    valkey) server=/work/multi81/refs/valkey-source/src/valkey-server ;;
    nazo-wire) server=build-baseline/release/nazo-state-server ;;
  esac
  taskset -c 4-8 build-client/release/acceptance-closed --engine "$arm" --server "$server" \
    --mode memory --workload "$work" --keys "$keys" --payload 64 --threads 4 --pipeline 1 \
    --wire-arity 0 --io-threads 1 --pass verify --seconds 1 --warmup .35 --fixed-batches 128 \
    --fixed-warmup-batches 32 --seed 8480001 --directory /work/atomic82/run-pilot "$@" \
    > "out/pilot-$arm.json"
done
PYTHONPATH=/work/repo/acceptance python3 capture_preflight.py


#!/usr/bin/env bash
# =============================================================================
# Hölle-ISA v1.0 (Hito 3) — Regresión lockstep Icarus Verilog vs modelo Rust
# =============================================================================
# Genera las imágenes .himg, exporta code.hex/weights.hex, produce las trazas
# de referencia con `holle-cli trace-ref`, ensambla el chip con
# `holle-cli assemble-chip` y ejecuta `tb/tb_holle_lockstep.v` en los cinco
# programas (seis configuraciones incluyendo QPU tight), comparando cada
# instrucción retirada/trap y los checkpoints de estado final.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

CLI="${CLI:-$ROOT/target/release/holle-cli}"
IVERILOG="${IVERILOG:-iverilog}"
VVP="${VVP:-vvp}"
IVL_FLAGS="${IVL_FLAGS:-}"
IVL_B="${IVL_B:-}"
WORK="${WORK:-.tb-work}"
MASK="000000000000140F"

if [ ! -x "$CLI" ]; then
    echo "== compilando holle-cli (release) =="
    cargo build --release --quiet
fi

mkdir -p "$WORK/hex"

echo "== construyendo imágenes .himg =="
"$CLI" build tests/boot_crystallize_topology.hisa -o "$WORK/boot.himg"
"$CLI" build tests/c0_priv_violation.hisa -o "$WORK/c0.himg"
"$CLI" build tests/cluster3_boot_propioception.hisa -o "$WORK/cluster3.himg"
"$CLI" build tests/hybrid_qec_circuit_flow.hisa \
    --profile profiles/qpu_rubidium_tweezers.qprf -o "$WORK/hybrid.himg"
"$CLI" build tests/supercalc_bio_geo.hisa -o "$WORK/supercalc.himg"

for name in boot c0 cluster3 hybrid supercalc; do
    "$CLI" export-hex "$WORK/$name.himg" --outdir "$WORK/hex/$name" >/dev/null
done

echo "== generando trazas de referencia (modelo Rust) =="
"$CLI" trace-ref "$WORK/boot.himg" --max-steps 100 -o "$WORK/boot.ref" >/dev/null
"$CLI" trace-ref "$WORK/c0.himg" --cluster 0 --max-steps 10 -o "$WORK/c0.ref" >/dev/null
"$CLI" trace-ref "$WORK/cluster3.himg" --inject-anomaly --max-steps 125 -o "$WORK/cluster3.ref" >/dev/null
"$CLI" trace-ref "$WORK/hybrid.himg" --profile profiles/qpu_rubidium_tweezers.qprf \
    --max-steps 60 -o "$WORK/hybrid.ref" >/dev/null
"$CLI" trace-ref "$WORK/hybrid.himg" --profile profiles/qpu_rubidium_tight.qprf \
    --max-steps 60 -o "$WORK/hybrid_tight.ref" >/dev/null
"$CLI" trace-ref "$WORK/supercalc.himg" --max-steps 60 -o "$WORK/supercalc.ref" >/dev/null

echo "== ensamblando chip Lego =="
"$CLI" assemble-chip --bricks c3,c0,systolic,noc_ring,qpu_bridge \
    --bios-mask "0x$MASK" -o "$WORK/holle_assembled_chip.v" \
    --socket "$WORK/holle_gen9_socket.v"

echo "== compilando testbench lockstep =="
# shellcheck disable=SC2086
if [ -n "$IVL_B" ]; then
    "$IVERILOG" -B "$IVL_B" $IVL_FLAGS -g2012 -o "$WORK/lockstep.vvp" \
        tb/tb_holle_lockstep.v "$WORK/holle_assembled_chip.v"
else
    "$IVERILOG" $IVL_FLAGS -g2012 -o "$WORK/lockstep.vvp" \
        tb/tb_holle_lockstep.v "$WORK/holle_assembled_chip.v"
fi

run_case() {
    local name="$1"; shift
    echo "--- $name ---"
    "$VVP" "$WORK/lockstep.vvp" "$@" 2>&1 | tee "$WORK/$name.log" | \
        grep -E 'FAIL|LOCKSTEP (PASS|FAIL|STATS)' || true
    if ! grep -q 'LOCKSTEP PASS' "$WORK/$name.log"; then
        echo "ERROR: fallo lockstep en $name" >&2
        exit 1
    fi
}

H="$WORK/hex"
run_case boot \
    +CODE="$H/boot/code.hex" +REF="$WORK/boot.ref" \
    +SCENARIO=0 +MAXSTEPS=100 +BIOSMASK="$MASK"
run_case c0 \
    +CODE="$H/c0/code.hex" +REF="$WORK/c0.ref" \
    +SCENARIO=1 +CLUSTER=0 +MAXSTEPS=10 +BIOSMASK="$MASK"
run_case cluster3 \
    +CODE="$H/cluster3/code.hex" +WEIGHTS="$H/cluster3/weights.hex" +WADDR=10000 \
    +REF="$WORK/cluster3.ref" +SCENARIO=2 +MAXSTEPS=125 +ANOMALY=1 +BIOSMASK="$MASK"
run_case hybrid \
    +CODE="$H/hybrid/code.hex" +REF="$WORK/hybrid.ref" \
    +SCENARIO=3 +MAXSTEPS=60 +QPU=1 +SUBSTRATE=1 +COHERENCE=6400 \
    +GATE_NS=120 +READOUT_NS=180 +TOPO_NS=420 +MAXQ=8 +TIGHT=0 +BIOSMASK="$MASK"
run_case hybrid_tight \
    +CODE="$H/hybrid/code.hex" +REF="$WORK/hybrid_tight.ref" \
    +SCENARIO=3 +MAXSTEPS=60 +QPU=1 +SUBSTRATE=1 +COHERENCE=1000 \
    +GATE_NS=120 +READOUT_NS=180 +TOPO_NS=420 +MAXQ=8 +TIGHT=1 +BIOSMASK="$MASK"
run_case supercalc \
    +CODE="$H/supercalc/code.hex" +WEIGHTS="$H/supercalc/weights.hex" +WADDR=10000 \
    +REF="$WORK/supercalc.ref" +SCENARIO=4 +MAXSTEPS=60 +BIOSMASK="$MASK"

echo "== LOCKSTEP GLOBAL PASS (6/6 configuraciones) =="

#!/data/data/ai.antigem/files/usr/bin/bash
# Session-0 health gate for the Prototype Rust+wGPU workspace.
# Prints one line per check and exits non-zero only for hard failures
# that block coding.  Android-host limitations (Ghidra native decompiler,
# /usr/bin/env) are reported as WARN with the project's working fallback.
set -u
# NOTE: /storage is a noexec mount; run this as `bash scripts/health_check.sh`.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA="/storage/emulated/0/Antigem"
export PATH="$HOME/.cargo/bin:$HOME/projects/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/data/user/0/ai.antigem/files/home/projects/proto-rs-target-test}"
export JAVA_HOME="${JAVA_HOME:-/data/data/ai.antigem/files/usr/lib/jvm/java-21-openjdk/}"

fail=0
ok()   { printf 'ok    %s\n' "$*"; }
warn() { printf 'warn  %s\n' "$*"; }
bad()  { printf 'FAIL  %s\n' "$*"; fail=$((fail+1)); }

echo "== toolchain =="
for c in rustc cargo; do
  if v=$("$c" --version 2>/dev/null); then ok "$c  $v"; else bad "$c missing"; fi
done
if cargo clippy --version >/dev/null 2>&1; then ok "clippy $(cargo clippy --version)"; else bad "cargo clippy missing"; fi
if rustup target list --installed 2>/dev/null | grep -q aarch64-linux-android; then
  ok "target aarch64-linux-android installed"
else
  warn "rustup target list unavailable; the native toolchain itself is aarch64"
fi

echo "== java / node / procps =="
if [ -n "$JAVA_HOME" ] && "$JAVA_HOME/bin/java" -version >/dev/null 2>&1; then
  ok "java $("$JAVA_HOME/bin/java" -version 2>&1 | head -1)"
  ok "JAVA_HOME=$JAVA_HOME"
else
  bad "JAVA_HOME/java unusable (JAVA_HOME=$JAVA_HOME)"
fi
if v=$(node -v 2>/dev/null); then ok "node $v"; else bad "node missing"; fi
if v=$(npm -v 2>/dev/null); then ok "npm $v"; else bad "npm missing"; fi
if ps --version >/dev/null 2>&1; then ok "ps ($(ps --version 2>&1 | head -1))"; else bad "procps ps missing"; fi

echo "== RE / parity tools =="
if [ -x "$HOME/projects/bin/rea" ] || command -v rea >/dev/null 2>&1; then
  ok "rea CLI $("$HOME/projects/bin/rea" --version 2>/dev/null || rea --version 2>/dev/null)"
else
  bad "rea CLI missing"
fi
# Ghidra 12.2 is installed but its native decompiler is x86-only; the
# Android arm64 host cannot run it.  Project evidence path is x86dis.py.
if "$HOME/projects/bin/rea" doctor --json 2>/dev/null | grep -q '"ghidra-native_decompiler"[^}]*"ok":true'; then
  ok "rea/Ghidra native decompiler healthy"
else
  warn "rea/Ghidra native decompiler unavailable on android/arm64; using re/tools/x86dis.py (capstone)"
fi
ra=$(rust-anything doctor 2>&1)
if echo "$ra" | grep -q 'ok        cargo' && echo "$ra" | grep -q 'ok        node'; then
  if echo "$ra" | grep -q 'FAIL\|fail '; then
    warn "rust-anything doctor: core ok, optional tool missing"
  else
    ok "rust-anything doctor"
  fi
else
  bad "rust-anything doctor core"
fi

echo "== Android build stack =="
for c in aapt2 apksigner zip unzip keytool; do
  if p=$(command -v "$c"); then ok "$c $p"; else bad "$c missing"; fi
done
if [ -f "$HOME/dl/android-34/android.jar" ]; then ok "android.jar $HOME/dl/android-34/android.jar"; else bad "android.jar missing"; fi
if [ -x "$HOME/projects/bin/aarch64-linux-android24-clang" ]; then
  ok "aarch64-linux-android24-clang"
else
  bad "aarch64-linux-android24-clang missing"
fi
if [ -f "$HOME/prototype-apk/debug.keystore" ]; then ok "debug.keystore present"; else warn "debug.keystore missing (build script creates it)"; fi

echo "== reference trees =="
for d in "$DATA/re/arefaris" "$DATA/re/pablopenna" "$DATA/Always Use this/Prototype UE 5.9"; do
  if [ -d "$d" ]; then ok "ref $(basename "$d")"; else bad "missing ref $d"; fi
done

echo "== game data (read-only) =="
for f in prototypeenginef.dll art.rcf scripts.rcf cells.rcf 00audio.rcf movies.rcf; do
  if [ -r "$DATA/$f" ]; then ok "$f ($(stat -c %s "$DATA/$f") B)"; else bad "unreadable $DATA/$f"; fi
done

echo "== workspace =="
cd "$ROOT" || { bad "workspace $ROOT"; exit 1; }
if [ "$(git rev-parse --is-inside-work-tree 2>/dev/null)" = "true" ]; then
  ok "git repo $(git log -1 --oneline 2>/dev/null)"
else
  bad "not a git repository"
fi
if cargo check --workspace --quiet 2>/dev/null; then ok "cargo check --workspace"; else bad "cargo check --workspace"; fi

echo "== baseline tests =="
a=$(cargo test -q -p prototype-android --features winit-app --lib 2>/dev/null | grep 'test result' | tail -1)
r=$(cargo test -q -p prototype-render --lib 2>/dev/null | grep 'test result' | tail -1)
echo "android: $a"
echo "render:  $r"
an=$(echo "$a" | grep -oE '[0-9]+ passed' | head -1 | awk '{print $1}')
rn=$(echo "$r" | grep -oE '[0-9]+ passed' | head -1 | awk '{print $1}')
[ -n "$an" ] && [ "$an" -ge 177 ] && ok "baseline android >=177 passed ($an)" || bad "android baseline regressed ($an)"
[ -n "$rn" ] && [ "$rn" -ge 168 ] && ok "baseline render >=168 passed ($rn)" || bad "render baseline regressed ($rn)"

echo
if [ "$fail" -eq 0 ]; then echo "HEALTH CHECK: PASS (warnings are documented Android-host limits)"; else echo "HEALTH CHECK: $fail hard failure(s)"; fi
exit "$fail"

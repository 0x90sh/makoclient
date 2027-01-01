# Runs on GitHub: the commits of the split one by one, and the same answers, tree and suggestions before and after.
set -uo pipefail
export CARGO_TERM_COLOR=never
OLD=$1; NEW=$2; FROM=$3
cp -r k0 /tmp/k0
sum=/tmp/summary.txt; : > $sum
S=crates/mako-integrated-server/src/v774/server
say() { echo "@@ $*" | tee -a $sum; }
snapshot() {
  cp /tmp/k0/k0_snapshot.rs $S/k0_snapshot.rs
  sed -i 's/^mod lids;/#[cfg(test)]\nmod k0_snapshot;\nmod lids;/' $S.rs
  K0_OUT=/tmp/k0/$1 RUSTFLAGS= cargo test -p mako-integrated-server --lib k0_snapshot -- --nocapture 2>&1 | tail -15
  say "snapshot $1: exit ${PIPESTATUS[0]}, $(wc -c < /tmp/k0/$1/answers.txt) bytes, $(grep -c '^/' /tmp/k0/$1/answers.txt) commands, sha $(sha256sum < /tmp/k0/$1/answers.txt | cut -c1-16)"
  git checkout -q -- . ; rm -f $S/k0_snapshot.rs
}
if [ -z "${ONLY_COMMITS:-}" ]; then
git checkout -q $OLD && snapshot old
git checkout -q $NEW && snapshot new
if cmp /tmp/k0/old/answers.txt /tmp/k0/new/answers.txt; then say "answers: the same bytes"; else say "answers DIFFER"; diff /tmp/k0/old/answers.txt /tmp/k0/new/answers.txt | cut -c1-400 | head -60; fi
for r in true false; do
  if cmp /tmp/k0/old/tree-$r.txt /tmp/k0/new/tree-$r.txt; then say "tree $r: each command the same, $(head -1 /tmp/k0/new/tree-$r.txt), $(wc -c < /tmp/k0/new/tree-$r.txt) bytes"; else say "tree $r DIFFER"; fi
done
grep -ao "commands\.[a-z.]*\|argument\.[a-z.]*\|parsing\.[a-z.]*" <(python3 -c "
import sys
for l in open('/tmp/k0/new/answers.txt'):
    if l[:3] in(' o ',' g ') and 'bytes' not in l: print(bytes.fromhex(l[3:].strip()).decode('latin1').replace(chr(10),' '))") | sort | uniq -c | sort -rn | head -70
C=crates/mako-client-v774
mkdir -p $C/k0
for w in old new; do for r in true false; do cp /tmp/k0/$w/tree-$r.bin $C/k0/$w-$r.bin; done; done
cp /tmp/k0/lines.txt $C/k0/
python3 - <<'P'
p='crates/mako-client-v774/src/v774_command_line.rs'
s=open(p).read().rstrip()
assert s.endswith('}')
open(p,'w').write(s[:-1]+open('/tmp/k0/client_test.rs').read()+'}\n')
P
RUSTFLAGS= cargo test -p mako-client-v774 k0_ -- --nocapture > /tmp/client.txt 2>&1; code=$?
grep -A12 "^error" /tmp/client.txt | head -60; grep "^k0:\|panicked\|test result: .* [1-9][0-9]* passed" -A6 /tmp/client.txt | cut -c1-1500 | head -40
say "tree and suggestions: exit $code $(grep '^k0:' /tmp/client.txt | tr '\n' ' ')"
git checkout -q -- . ; rm -rf $C/k0
fi
for c in $(git rev-list --reverse $FROM..$NEW); do
  git checkout -q $c
  name="$(git log -1 --format='%h %s')"
  cargo fmt --all --check > /tmp/fmt.txt 2>&1; f=$?
  cargo clippy -p mako-integrated-server --all-targets > /tmp/clippy.txt 2>&1; l=$?
  [ $l = 0 ] || grep -A14 "^error" /tmp/clippy.txt | head -60
  cargo test -p mako-integrated-server --test v774_commands > /tmp/test.txt 2>&1; t=$?
  [ $t = 0 ] || tail -30 /tmp/test.txt
  say "$name: fmt $f clippy $l tests $t $(grep '^test result' /tmp/test.txt | cut -c1-40)"
done
echo; cat $sum
! grep -q "DIFFER\|exit [1-9]\|fmt [1-9]\|clippy [1-9]\|tests [1-9]" $sum

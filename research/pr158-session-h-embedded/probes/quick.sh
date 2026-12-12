set -eu
a=$1
(cd "$a"
 git add src
 git diff --cached 246ce0d512032b5a8d441bae137096ff1417afa0 --name-only -- src | xargs -r rustfmt --config skip_children=true --edition 2024
 git add src
 git diff --cached 246ce0d512032b5a8d441bae137096ff1417afa0 -- src >../"$a".diff
 git write-tree
 export CARGO_TARGET_DIR="$PWD"/target-union
 cargo build --release --locked -j10 -p nazo-state --no-default-features --features fixed-clock,key-watch,replication,vector,timeseries,probabilistic,search,json)
bash link.sh "$a" union
bash alink.sh "$a" union

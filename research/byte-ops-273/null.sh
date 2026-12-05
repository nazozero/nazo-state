set -eu
id=$1
mkdir null
cp panel/*.py null/
for f in meter hot paced base-server; do ln panel/$f null/$f; done
ln panel/base-server null/new-server
ln panel/prior-abi null/abi
cd null
python3 - <<'PY'
from pathlib import Path
for path in ['panel.py','panel_confirm.py']:
 p=Path(path);s=p.read_text();a="'nazo' if arm=='base' else 'bytes'";assert s.count(a)==1;p.write_text(s.replace(a,"'nazo'"))
PY
sh ../panel-run.sh "$id"

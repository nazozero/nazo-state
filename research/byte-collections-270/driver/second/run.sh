set -eu
id=$1
chmod +x abi meter hot paced base-server new-server old120-server
sha256sum abi meter hot paced base-server new-server old120-server >identity.sha
python3 extra.py
python3 confirm.py
python3 panel.py "$id" tcp
python3 hot268.py "$id"
python3 offer268.py "$id"
python3 panel.py "$id" embedded
python3 boundary.py "$id"
python3 panel_confirm.py "$id" tcp
python3 panel_confirm.py "$id" embedded
python3 footprint.py "$id"
touch finished

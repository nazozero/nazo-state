from pathlib import Path
s=Path('panel.py').read_text().replace('range(2):','range(2,3):').replace("host+'-'+sys.argv[2]+'.jsonl'","host+'-'+sys.argv[2]+'-confirm.jsonl'")
Path('panel_confirm.py').write_text(s)

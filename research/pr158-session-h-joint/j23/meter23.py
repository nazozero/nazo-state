from pathlib import Path
p=Path('session_panel.py').read_text()
i=p.index('    opt={')
j=p.index("    b='bin/sessions-",i)
p=p[:i]+'''    binary = 'burst' if arm=='alias' else arm.removesuffix('Off')
    copt='off-cpu-tracking='+('no' if arm.endswith('Off') else 'yes')
'''+p[j:]
Path('meter.py').write_text(p)

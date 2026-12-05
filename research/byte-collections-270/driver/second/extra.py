from pathlib import Path
p=Path('hot.py');s=p.read_text().replace("for a in order(idx,31):","for a in ['base','new'][::1 if idx==0 else -1]:\n  progs['Nazo']=a+'-server'").replace('serve(a,4','serve("Nazo",4');Path('hot268.py').write_text(s)
p=Path('open.py');s=p.read_text().replace('for a in order(r,j):',"for a in ['base','new'][::1 if (r+j+idx)%2==0 else -1]:\n    progs['Nazo']=a+'-server'").replace('serve(a,4','serve("Nazo",4');Path('offer268.py').write_text(s)

"""All named feature subsets, including the empty default alias."""
import itertools,json,subprocess
for target in ('x86_64-unknown-linux-gnu','i686-unknown-linux-gnu'):
    for k in range(4):
        for features in itertools.combinations(('default','persistence','fixed-clock'),k):
            args=['cargo','check','--locked','-p','nazo-state','--lib','--target',target,
                  '--no-default-features','--message-format=json']
            if features: args+=['--features',','.join(features)]
            p=subprocess.run(args,capture_output=True,text=True)
            errors=[j['message']['message'] for row in p.stdout.splitlines() if
                    (j:=json.loads(row)).get('reason')=='compiler-message' and j['message']['level']=='error']
            if target.startswith('i686'):
                assert p.returncode and errors==['nazo-state requires a 64-bit target'],(p.stderr,errors)
            else:assert p.returncode==0 and not errors,(p.stderr,errors)
            print(json.dumps(dict(target=target,features=features,exit=p.returncode,errors=errors)),flush=True)

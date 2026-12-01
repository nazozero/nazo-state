"""Finite, independent index-model check for the frozen Rust loop structure."""
import itertools, json

def check(inputs, present):
    # Each position carries its identity so last-value wins can be checked.
    data = list(enumerate(inputs))
    keys = []
    for i, key in enumerate(inputs):
        if key in keys:
            j = keys.index(key)
        else:
            j = len(keys)
            keys.append(key)
        data[j], data[i] = data[i], data[j]
    del data[len(keys):]
    wanted = {key: index for index,key in enumerate(inputs)}
    assert list(wanted)==keys
    assert [(wanted[key],key) for key in keys]==data
    existing = [(key in present) for key in keys]
    old = {key:-key-1 for key in present}
    tree = old.copy()
    for i,(version,key) in enumerate(data):
        if existing[i]:
            data[i] = (tree[key],key)
            tree[key] = version
    for i in reversed(range(len(keys))):
        if not existing[i]:
            data[i],data[-1]=data[-1],data[i]
            version,key=data.pop()
            assert key==keys[i] and key not in tree
            tree[key]=version
    assert tree==old|wanted
    assert {key:v for v,key in data}=={key:old[key] for key in keys if key in old}

count=0
for n in range(7):
    for keys in itertools.product(range(3),repeat=n):
        for mask in range(8):
            check(keys,{k for k in range(3) if (1<<k)&mask})
            count+=1
large=0
for keys in [tuple(range(64)),tuple(reversed(range(64))),tuple(k%5 for k in range(64)),(0,)*64]:
    for mask in [set(),set(range(64)),set(range(0,64,2)),set(range(1,64,2)),set(range(32)),set(range(32,64)),{10,21,40,63}]:
        check(keys,mask)
        large+=1
print(json.dumps({'exhaustive_len_0_through_6_three_keys_eight_residency_masks':count,'raw_64_boundary_patterns':large,'result':'all checks passed'}))

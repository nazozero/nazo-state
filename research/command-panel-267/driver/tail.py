from grid import *
# Exactly two predeclared rotations on each host. 131072 individual replies per cell.
with open(host+'-tail.jsonl','x',buffering=1) as f:
 for r in range(2):
  test_profile(f,('tail',4,16,1,64,131072,131072),commands+mixed,r,engines)

# Independent check of the symbolic reserve-cost obstruction

Date: 2026-11-29. This note reviews only the root researcher's supplied argument and the same team's previously audited eight-object example. It does not modify the earlier raw audit or claim an allocator lower bound.

## Verdict

**The proposed statement for integer a >= 7 is correct.** Its proof is complete after making the multiplicities in the all-pairs case explicit and applying parity to the offset sum 17, rather than informally to an unspecified total.

There is also a simple strengthening: **the same result holds for every integer a >= 4**. The actual multiplicities improve the separation of block-cardinality ranges. At a=3 an explicit legal partition violates the formula, so the lower endpoint 4 cannot be lowered to 3 for this statement.

## Exact statement

The eight labelled objects have size multiset

    {a, a+1, a+2, a+2, a+3, a+3, a+3, a+3}.

Let P range over partitions into nonempty blocks of cardinality at most three and with at most two distinct exact block totals. Let R(P) be the sum of those distinct totals, i.e. one representative's volume for each type. For every integer a >= 4,

    min_P R(P) = 5a + 9,
    R0 = a + (a+1) + (a+2) + (a+3) = 4a + 6.

Thus the least possible representative volume exceeds the four-size singleton control by a+3 units. This is exclusively a statement about the specified partitions and representative-volume metric.

## 1. Cardinality separation

Given the actual multiset, the reachable total ranges are contained in:

| Block cardinality | Range containing every reachable total |
|---|---|
| One | [a, a+3] |
| Two | [2a+1, 2a+6] |
| Three | [3a+3, 3a+9] |

The two lower endpoints use the fact that only one object has size a and only one has size a+1. For a >= 4,

    a+3 < 2a+1,
    2a+6 < 3a+3.

Therefore equal block totals imply equal block cardinalities. At most two total types allow at most two cardinalities, and if two cardinalities appear, all blocks of either cardinality have a common total.

The root's looser ranges [a,a+3], [2a,2a+6], [3a,3a+9] also suffice for a >= 7.

The total size is 8a+17. Equivalently, the sum of the eight offsets 0,1,2,2,3,3,3,3 is 17. All subsequent parity arguments concern this integral offset sum after subtracting the compulsory 8a.

## 2. One-cardinality partitions

All singletons require four distinct totals, so they are excluded. All triples are impossible because 3 does not divide 8.

For all pairs there are four blocks. If there is only one total, its offset k would satisfy 4k=17, impossible. Otherwise write their two offset totals as c and d, each in [0,6], with multiplicities k and 4-k, where k is 1, 2 or 3.

    k*c + (4-k)*d = 17.

The case k=2 has an even left side. Up to exchanging the two names, k=1. Solving c+3d=17 with 0<=c,d<=6 yields exactly:

- one pair of offset total 5 and three pairs of offset total 4;
- one pair of offset total 2 and three pairs of offset total 5.

The first case cannot cover the unique offset-0 object: its partner has offset at most 3, so their total cannot be 4 or 5. Alternatively, three offset-4 pairs would already need more available copies of offsets 1 and 2 than supplied. The second case needs three offset-5 pairs, each necessarily [2,3], but only two offset-2 objects exist. Both fail.

## 3. Two-cardinality partitions other than pairs plus triples

### Singletons and pairs

Write s+2p=8 with s,p positive. Since all singletons have a common size and the maximum multiplicity is four, s<=4. The only possibilities are (s,p)=(2,3) and (4,2).

For (2,3), the singleton offset j must be 2 or 3, the only values occurring at least twice. If k is the common pair offset total, then

    2j + 3k = 17.

Neither j=2 nor j=3 permits integral k. For (4,2), the offset equation 4j+2k=17 has an even left side. Thus neither shape is feasible.

### Singletons and triples

Write s+3t=8 with s,t positive. The possibilities are (s,t)=(5,1) and (2,2). Five equal singletons exceed every size's multiplicity. The other case requires 2j+2k=17, again impossible by parity of offsets.

This exhausts all alternatives: at most two cardinalities can occur.

## 4. The only possible shape and the exact minimum

Pairs and triples must satisfy 2p+3t=8 with p,t positive. Hence p=1 and t=2.

Let the common triple total be T=3a+c and the pair total P=2a+d. The offset equation is

    2c+d=17.

The actual pair has d>=1, since there is only one offset-0 object. Therefore c<=8. It follows that

    R = T+P = 5a+c+d = 5a+17-c >= 5a+9.

The weaker d>=0 bound in the root argument also works: c is integral, so 2c<=17 still gives c<=8. There is no constant error here.

Equality is attained by

    [a,a+1],
    [a+2,a+3,a+3],
    [a+2,a+3,a+3].

Their two exact totals are 2a+1 and 3a+8, and their sum is 5a+9. They use each labelled object exactly once. For a=8 this recovers the independently enumerated minimum 49 versus R0=38.

## 5. Why a=3 is outside the result

At a=3, the input is {3,4,5,5,6,6,6,6}. The legal partition

    [3,4,5] -> 12,
    [6,6] -> 12,
    [6,6] -> 12,
    [5] -> 5

has at most three members per block and only two totals. Its R is 17, which is less than the proposed formula 5a+9=24. The collision between pair and triple totals is exactly what the range separation excludes for a>=4.

No minimality claim for R at a=3 is needed: this witness suffices to refute extending the formula to that parameter.

## Review disposition

Accept the root's a>=7 family. Prefer the slightly stronger a>=4 formulation if the tighter ranges are included. Preserve the distinction between representative-volume cost and runtime, data movement, or universal allocator space. The result requires no conjectural 2026 theorem and no additional computation.

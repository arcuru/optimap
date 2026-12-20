# HashedBTree _(proposal — not yet implemented)_

> **Status:** Design sketch. Not on the build path. Read this to decide whether the data structure is worth building; nothing in `src/` references it yet.

A B+ tree ordered by `hash(K)` rather than by `K`. It would implement `HashedMap`, **not** `SortedMap`: hash order is not key order, so the proposal offers neither key ranges nor sorted iteration.

## Why

Most OptiMap types implement only one of `HashedMap` and `SortedMap`. `FlatBTree` implements both: its `HashedMap` implementation is for `GenericSet` compatibility, and borrowed lookups through it scan the leaves in O(n) because the query need not implement `Ord`. `SortedMap` and the common `Map` facade use `FlatBTree`'s native ordered lookup.

`HashedBTree` would instead use a hash to descend the tree without requiring `Ord`. Growing the tree would split nodes rather than rehash the whole map. That removes one source of insertion spikes, but equal-hash scans and arena growth can still make individual operations expensive.

## High-level structure

Identical to `FlatBTree`, with two changes:

1. **Comparison key is `hash(K)`, not `K`.** Each leaf slot holds the precomputed `u64` hash alongside the `(K, V)` pair: `[hash: u64][key: K][value: V]`.
2. **Equal-hash runs**: keys with the same hash occupy consecutive slots, potentially across multiple leaves. Lookup compares keys for equality within the run.

Internal nodes hold separator hashes (`u64`, fixed size, no `K` dependence on internal layout) plus child pointers. The doubly linked leaf chain lets a scan continue across leaf boundaries.

## API surface (`HashedMap`)

All hash-dispatch ops, identical signatures to today's hash maps:

```rust
fn get<Q>(&self, q: &Q) -> Option<&V> where K: Borrow<Q>, Q: Hash + Eq + ?Sized;
fn insert(&mut self, k: K, v: V) -> Option<V>;
fn remove<Q>(&mut self, q: &Q) -> Option<V> where K: Borrow<Q>, Q: Hash + Eq + ?Sized;
fn entry(&mut self, k: K) -> Entry<'_, K, V>;
fn iter(&self) -> /* unspecified order */;
// ... etc.
```

The proposal omits the sorted-only operations: `first_key_value`, `pop_first/last`, `range`, `iter_sorted`, `split_off`, and `append`. `iter()` has unspecified order, like a hash map.

A `raw_entry` API could use the same lookup primitive: a hash and an equality closure.

## Complexity

For `n` stored keys and `r` keys with the queried hash, descent takes O(log n) and the equality scan takes up to O(r). The table counts tree and scan work, excluding the cost of hashing, individual equality comparisons, and arena allocation or growth.

| Op                     | Worst-case work                                  |
| ---------------------- | ------------------------------------------------ |
| `get` / `contains_key` | O(log n + r)                                     |
| `insert`               | O(log n + r), plus up to O(log n) for splits       |
| `remove`               | O(log n + r), plus up to O(log n) for rebalancing  |
| `iter` (full)          | O(n)                                             |

Well-distributed hashes should keep most runs short, but do not bound `r`: all `n` keys can share one hash. Lookup, removal, and insertion's duplicate check can therefore scan the entire map. There is no table-wide rehash on growth, but reusing `FlatBTree`'s arena would still allow reallocations that move existing nodes.

## Node layout

Same arena machinery as `FlatBTree` — `[u8; 256]` nodes, `u32` NodeIdx, parent pointers in the header. Diffs from `FlatBTree`:

**Leaf node (256 B):**

```text
[Header 8B][hashes: u64 × LEAF_CAP][keys: K × LEAF_CAP][values: V × LEAF_CAP][prev: u32][next: u32]
```

The hashes array gets its own region so the search loop touches one cache line of hashes before pulling in keys/values. At `size_of::<K>() = 8` and `size_of::<V>() = 8`, `LEAF_CAP` shrinks vs `FlatBTree` because the 8 B hash per slot is overhead — call it `LEAF_CAP_HB ≈ LEAF_CAP / 1.5` for u64/u64. For larger K (e.g. String, 24 B), the hash is a much smaller fraction and the gap narrows.

**Internal node (256 B):**

```text
[Header 8B][hashes: u64 × INTERNAL_CAP][children: u32 × (INTERNAL_CAP + 1)]
```

Hash-only separators are _strictly cheaper_ than `FlatBTree`'s `K` separators when `size_of::<K>() > 8` — internal fan-out for `K: String` jumps from 8 to ~20.

## Search

```text
1. h = hash(k)
2. Descend by hash to the lower bound for h, so repeated separators
   cannot skip the beginning of an equal-hash run.
3. Starting at that lower bound, scan while the slot hash equals h,
   comparing keys for equality and following leaf links as needed.
4. Return the matching slot or None.
```

Insertion uses the same search to replace an existing equal key or establish that no duplicate exists before inserting. A full leaf splits as usual; an equal-hash run need not stay in one leaf because the scan follows the chain.

## Why this is not a hash map

It deliberately doesn't have:

- **Tags / SIMD probing** — the structure is a tree, not a probe loop.
- **Load factor / rehash** — no fixed array to fill or grow.
- **Cache-line group ops** — node size is set by tree fan-out, not SIMD.

It deliberately doesn't have, vs `FlatBTree`:

- **Range queries / sorted iteration** — hash order is meaningless.

The only thing it shares with `FlatBTree` is the arena + node layout machinery; the only thing it shares with the hash maps is the `HashedMap` trait dispatch.

## When you'd reach for it

This design is a candidate for workloads that don't need ordered operations and where table-wide rehashes contribute to insertion latency. Whether avoiding rehashes improves tail latency after accounting for descent, collision scans, and arena growth is unmeasured.

## Implementation plan (when / if built)

This factoring lets `HashedBTree` reuse most of `FlatBTree`'s code:

1. **Generalise `flat_btree::raw::RawBTree` to a comparator trait.** Today the inherent methods take `&self` and call `<K as Ord>::cmp` inline; lift that to `C: Comparator<K>` (where `Comparator` is private to the crate) and pass a `KeyCmp` (current behaviour) or `HashCmp` (new) at the type level.
2. **Add `HashedBTreeLeaf` / `HashedBTreeInternal` node layouts** with the hash array, parameterised by `C`.
3. **Expose `HashedBTree<K, V, S>`** as a fresh type alias / wrapper identical to `FlatBTree` minus the sorted-only API. Implements only `HashedMap`.
4. **Bench against IPO64 / Splitsies** at the workloads where hash-map tail latency matters: large K/V, high churn, p99 lookup hit.

Step 1 is the big one — it's a generalisation of the entire tree codebase. Estimate: 1-2 weeks of focused work, mostly in `flat_btree/raw.rs`. Subsequent steps are largely composition.

## Open questions

- How do lookup and memory use compare with existing hash tables for small keys such as `u64` versus larger keys, given the per-slot 8 B hash overhead?
- Does the `OptiMap` policy engine want to route to `HashedBTree` automatically? Probably not by default — it'd require new `Hint` variants (`Hint::TailLatency`?) and a load-factor-independent threshold.
- Is `&raw const`/`&raw mut` discipline in `flat_btree::raw` already strict enough that `HashedBTree`'s `raw_entry` would land for free? (Yes, modulo the comparator refactor.)
